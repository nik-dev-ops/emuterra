//! `emt known-hosts ls|rm|add`.
//!
//! ## What this is for
//!
//! * **"what does my `known_hosts` hold?"** — the window answers it for one
//!   host at a time, and only while it is open.
//! * **"the key of this host changed and I cannot get in"** — the window's
//!   dialogue offers to *replace* the line, but a person who cannot reach the
//!   window (a headless server, a locked desktop, a script) has to be able to
//!   remove the line from a shell. `known-hosts rm` is that.
//!
//! ## The rules the window has, and this command obeys
//!
//! * `rm` touches the user's own files, and a global file only when `--file`
//!   names it explicitly.
//! * **Nothing is written before the person has compared the fingerprint.**
//!   `add` fetches the key (the connect stops right after the key exchange, so
//!   no credential is sent) and writes **only** if the offered fingerprint is
//!   exactly the one given.
//! * **The file belongs to the user.** The parser keeps every byte, and a
//!   removal takes one line out and changes nothing else — see
//!   `emuterra_core::known_hosts`.
//!
//! ## The `trust` feature
//!
//! The commands need `emuterra-core`: the `known_hosts` parser, the SSH stack
//! behind `add` and the secret store. That is **292** packages against the
//! **43** of the default CLI, so the commands are behind the `trust` feature
//! and the **shipped** build has it. A build without it says so — it does not
//! and the **shipped** build has it. A build without it says so — it does not
//! pretend the command does not exist, and it does not pretend to work.

use crate::{Ctx, KnownHostsAction, Output, EXIT_CONFIG};

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: KnownHostsAction) -> u8 {
    output(ctx, action).print()
}

/// The command's output **without** printing it — the shape a test reads.
///
/// The two are the same computation: `run` is `output` plus the printing, so a
/// test that reads `output` reads exactly what the user sees.
pub fn output(ctx: &Ctx, action: KnownHostsAction) -> Output {
    #[cfg(feature = "trust")]
    {
        trust::run(ctx, action)
    }
    #[cfg(not(feature = "trust"))]
    {
        let _ = (ctx, action);
        not_built()
    }
}

/// The message of a build that does not have the commands.
///
/// It **names the feature** and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo, and
/// there is no typo: the command exists and this build cannot do it.
#[cfg(not(feature = "trust"))]
fn not_built() -> Output {
    Output::fault(
        format!(
            "✗ {}\n  {}\n  {}\n",
            crate::i18n::t("cmd.known-hosts.not-built"),
            crate::i18n::t("cmd.known-hosts.not-built-feature"),
            crate::i18n::t("cmd.known-hosts.not-built-build")
        ),
        EXIT_CONFIG,
    )
}

#[cfg(feature = "trust")]
mod trust {
    use super::*;
    use crate::{EXIT_NOT_FOUND, EXIT_OK};
    use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
    use emuterra_core::known_hosts::{expand_home, EntryLine, KnownHosts};
    use emuterra_core::known_hosts_fetch::fetch_host_key;
    use emuterra_sshconf::{resolve_with, ResolvedHost};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    pub fn run(ctx: &Ctx, action: KnownHostsAction) -> Output {
        match action {
            KnownHostsAction::Ls { alias, file } => ls(ctx, alias.as_deref(), file.as_deref()),
            KnownHostsAction::Rm { host, port, file } => rm(ctx, &host, port, file.as_deref()),
            KnownHostsAction::Add {
                alias,
                accept_fingerprint,
                file,
                replace,
            } => add(ctx, &alias, &accept_fingerprint, file.as_deref(), replace),
        }
    }

    // ── ls ──────────────────────────────────────────────────────────────────

    fn ls(ctx: &Ctx, alias: Option<&str>, file: Option<&Path>) -> Output {
        let files = match files_to_read(ctx, alias, file) {
            Ok(f) => f,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };
        let store = match KnownHosts::load(&files) {
            Ok(s) => s,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let entries = match alias {
            Some(name) => match resolve_host(ctx, name, None) {
                Ok((host, port)) => store.entries_for(&host, port),
                Err(message) => return Output::fault(message, EXIT_CONFIG),
            },
            None => store.entries(),
        };

        if ctx.json {
            let list: Vec<serde_json::Value> = entries.iter().map(record).collect();
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({ "entries": list }))
                        .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        if entries.is_empty() {
            let mut out = String::new();
            out.push_str(&format!(
                "{}\n",
                crate::i18n::t_with(
                    "cmd.known-hosts.none",
                    &[(
                        "where",
                        &files
                            .iter()
                            .map(|f| emuterra_session::display_path(f))
                            .collect::<Vec<_>>()
                            .join(", "),
                    )]
                )
            ));
            if alias.is_none() {
                out.push_str(&format!(
                    "  {}\n",
                    crate::i18n::t("cmd.known-hosts.add-hint")
                ));
            }
            return Output {
                stdout: out,
                stderr: String::new(),
                code: EXIT_OK,
            };
        }

        let mut out = String::new();
        out.push_str(&format!(
            "{}\n\n",
            crate::i18n::t_counted(
                [
                    "cmd.known-hosts.count.one",
                    "cmd.known-hosts.count.few",
                    "cmd.known-hosts.count.many",
                ],
                entries.len(),
                &[
                    ("count", &entries.len().to_string()),
                    ("files", &files.len().to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            files.len(),
                        ),
                    ),
                ],
            )
        ));
        out.push_str(&format!(
            "  {:<34} {:<20} {:<16} {:<52} {}\n",
            crate::i18n::t("cmd.table.file-line"),
            crate::i18n::t("cmd.table.host"),
            crate::i18n::t("cmd.table.key-type"),
            crate::i18n::t("cmd.table.fingerprint"),
            crate::i18n::t("cmd.table.marker")
        ));
        for e in &entries {
            out.push_str(&format!(
                "  {:<34} {:<20} {:<16} {:<52} {}\n",
                format!("{}:{}", emuterra_session::display_path(&e.file), e.line),
                host_column(e),
                e.key_type,
                e.fingerprint_sha256,
                e.marker.as_deref().unwrap_or("—")
            ));
        }
        Output::data(out, EXIT_OK)
    }

    /// The host column: the pattern field, or `|1|…` for a hashed one.
    ///
    /// A hashed field is an HMAC, and a person cannot read one — printing it
    /// would be printing noise. The word "hashed" says what it is.
    fn host_column(e: &EntryLine) -> String {
        if e.hashed {
            "|1|… (hashed)".to_string()
        } else {
            e.patterns.clone()
        }
    }

    /// The JSON form of one entry — a **stable contract**.
    fn record(e: &EntryLine) -> serde_json::Value {
        serde_json::json!({
            "file": e.file.display().to_string(),
            "line": e.line,
            "patterns": if e.hashed { "|1|…".to_string() } else { e.patterns.clone() },
            "hashed": e.hashed,
            "key_type": e.key_type,
            "fingerprint_sha256": e.fingerprint_sha256,
            "marker": e.marker,
        })
    }

    // ── rm ──────────────────────────────────────────────────────────────────

    fn rm(ctx: &Ctx, host: &str, port: Option<u16>, file: Option<&Path>) -> Output {
        let (hostname, port) = match resolve_host(ctx, host, port) {
            Ok(v) => v,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };
        // **Only the user's own files.** A global file is a distribution's
        // trust, and writing one needs root; `--file` is the way to say "this
        // one, on purpose".
        let files = match file {
            Some(f) => vec![f.to_path_buf()],
            None => match user_files(ctx, host) {
                Ok(f) => f,
                Err(message) => return Output::fault(message, EXIT_CONFIG),
            },
        };

        let mut store = match KnownHosts::load(&files) {
            Ok(s) => s,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let matches = store.entries_for(&hostname, port);
        if matches.is_empty() {
            let mut message = format!(
                "✗ {}\n",
                crate::i18n::t_with(
                    "cmd.known-hosts.no-key",
                    &[("host", &hostname), ("port", &port.to_string())]
                )
            );
            message.push_str(
                &files
                    .iter()
                    .map(|f| emuterra_session::display_path(f))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            message.push('\n');
            message.push_str(&format!(
                "  {}\n",
                crate::i18n::t("cmd.known-hosts.list-hint")
            ));
            return Output::fault(message, EXIT_NOT_FOUND);
        }

        // **From the end backwards.** A removal takes the line out of the file,
        // so every line after it moves up by one; removing the highest number
        // first leaves the lower numbers valid.
        let mut removed: Vec<(PathBuf, usize)> = Vec::new();
        let mut failed: Option<String> = None;
        let mut by_file: Vec<(PathBuf, Vec<usize>)> = Vec::new();
        for m in &matches {
            match by_file.iter_mut().find(|(f, _)| f == &m.file) {
                Some((_, lines)) => lines.push(m.line),
                None => by_file.push((m.file.clone(), vec![m.line])),
            }
        }
        for (file, mut lines) in by_file {
            lines.sort_unstable_by(|a, b| b.cmp(a));
            for line in lines {
                match store.remove(&file, line) {
                    Ok(()) => removed.push((file.clone(), line)),
                    Err(e) => {
                        failed = Some(format!("✗ {e}\n"));
                        break;
                    }
                }
            }
        }
        if let Some(message) = failed {
            return Output::fault(message, EXIT_CONFIG);
        }

        if ctx.json {
            let list: Vec<serde_json::Value> = removed
                .iter()
                .map(|(file, line)| {
                    serde_json::json!({
                        "file": file.display().to_string(),
                        "line": line,
                    })
                })
                .collect();
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": list,
                        "count": removed.len(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        let mut out = String::new();
        for (file, line) in &removed {
            out.push_str(&format!(
                "✓ {}\n",
                crate::i18n::t_with(
                    "cmd.known-hosts.removed",
                    &[
                        ("where", &emuterra_session::display_path(file)),
                        ("line", &line.to_string()),
                    ]
                )
            ));
        }
        Output::data(out, EXIT_OK)
    }

    // ── add ─────────────────────────────────────────────────────────────────

    fn add(
        ctx: &Ctx,
        alias: &str,
        fingerprint: &str,
        file: Option<&Path>,
        replace: bool,
    ) -> Output {
        if !fingerprint.starts_with("SHA256:") {
            return Output::fault(
                format!(
                    "✗ {}\n",
                    crate::i18n::t_with(
                        "cmd.known-hosts.bad-fingerprint",
                        &[("fingerprint", fingerprint)]
                    )
                ),
                EXIT_CONFIG,
            );
        }
        let resolved = match resolve(ctx, alias) {
            Ok(r) => r,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };

        // The connect stops right after the key exchange: the key is fetched,
        // no credential is sent, and nothing is written yet.
        let legacy = emuterra_core::connect::LegacyRule::from_settings(
            &ctx.settings_lenient().unwrap_or_default(),
            ctx.bookmarks_path.clone(),
        )
        .allows(alias);
        let key = match fetch_host_key(&resolved, legacy) {
            Ok(k) => k,
            Err(e) => {
                return Output::fault(
                    format!(
                        "✗ {}\n",
                        crate::i18n::t_with(
                            "cmd.known-hosts.fetch-failed",
                            &[
                                ("host", &resolved.hostname),
                                ("port", &resolved.port.to_string()),
                                ("why", &e.to_string()),
                            ],
                        )
                    ),
                    EXIT_CONFIG,
                )
            }
        };

        if key.fingerprint_sha256 != fingerprint {
            return Output::fault(
                format!(
                    "✗ {host}:{port} offered {offered}, not {expected}\n  \
                     nothing was written; compare the two fingerprints and, if they \
                     are the same, run the command again with the right one\n",
                    host = resolved.hostname,
                    port = resolved.port,
                    offered = key.fingerprint_sha256,
                    expected = fingerprint,
                ),
                EXIT_CONFIG,
            );
        }

        let write_file = match file {
            Some(f) => f.to_path_buf(),
            None => match write_target(ctx, &resolved) {
                Ok(f) => f,
                Err(message) => return Output::fault(message, EXIT_CONFIG),
            },
        };

        // A host that already has a key of this type is not "unknown": adding a
        // second one would make both trusted, so the old entry is named and
        // `--replace` is the only way past it.
        let mut read = match files_to_read(ctx, Some(alias), file) {
            Ok(f) => f,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };
        if !read.contains(&write_file) {
            read.push(write_file.clone());
        }
        let mut store = match KnownHosts::load(&read) {
            Ok(s) => s,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let family = |kind: &str| -> String {
            if kind.contains("rsa") {
                "rsa".to_string()
            } else {
                kind.to_string()
            }
        };
        let mine = family(&key.algorithm);
        let existing: Vec<_> = store
            .entries_for(&resolved.hostname, resolved.port)
            .into_iter()
            .filter(|e| e.marker.is_none() && family(&e.key_type) == mine)
            .collect();
        if existing
            .iter()
            .any(|e| e.fingerprint_sha256 == key.fingerprint_sha256)
        {
            return Output::data(
                format!(
                    "✓ {}\n",
                    crate::i18n::t_with(
                        "cmd.known-hosts.already",
                        &[
                            ("host", &resolved.hostname),
                            ("port", &resolved.port.to_string()),
                        ],
                    )
                ),
                EXIT_OK,
            );
        }
        if !existing.is_empty() {
            let first = &existing[0];
            if !replace {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n  {}\n  {}\n",
                        crate::i18n::t_with(
                            "cmd.known-hosts.changed",
                            &[
                                ("alias", alias),
                                ("host", &resolved.hostname),
                                ("port", &resolved.port.to_string()),
                            ],
                        ),
                        crate::i18n::t_with(
                            "cmd.known-hosts.stored-key",
                            &[
                                ("old", &first.fingerprint_sha256),
                                ("file", &emuterra_session::display_path(&first.file)),
                                ("line", &first.line.to_string()),
                            ],
                        ),
                        crate::i18n::t_with(
                            "cmd.known-hosts.offered-key",
                            &[("new", &key.fingerprint_sha256)]
                        ),
                        crate::i18n::t("cmd.known-hosts.nothing-written")
                    ),
                    EXIT_CONFIG,
                );
            }
            // From the end backwards, so the numbers of the lines before stay valid.
            let mut doomed: Vec<_> = existing
                .iter()
                .filter(|e| e.file == write_file)
                .map(|e| e.line)
                .collect();
            doomed.sort_unstable_by(|a, b| b.cmp(a));
            for line in doomed {
                if let Err(e) = store.remove(&write_file, line) {
                    return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
                }
            }
        }
        let written = match store.append(
            &write_file,
            &resolved.hostname,
            resolved.port,
            &key,
            resolved.hash_known_hosts,
        ) {
            Ok(w) => w,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "file": written.file.display().to_string(),
                        "line": written.line,
                        "host": resolved.hostname,
                        "port": resolved.port,
                        "fingerprint_sha256": key.fingerprint_sha256,
                        "hashed": written.hashed,
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        Output::data(
            format!(
                "✓ {}\n",
                crate::i18n::t_with(
                    "cmd.known-hosts.added",
                    &[
                        ("host", &resolved.hostname),
                        ("port", &resolved.port.to_string()),
                        ("file", &emuterra_session::display_path(&written.file)),
                        ("line", &written.line.to_string()),
                    ],
                )
            ),
            EXIT_OK,
        )
    }

    // ── the files ───────────────────────────────────────────────────────────

    /// The files the command **reads**.
    ///
    /// With `--file`, that one. Otherwise the user's own files and — when a
    /// host is named — the global ones too, because a global file can hold an
    /// entry about that host and a listing that hid it would answer a different
    /// question than the one that was asked.
    fn files_to_read(
        ctx: &Ctx,
        alias: Option<&str>,
        file: Option<&Path>,
    ) -> Result<Vec<PathBuf>, String> {
        if let Some(f) = file {
            return Ok(vec![f.to_path_buf()]);
        }
        let name = alias.unwrap_or("");
        let resolved = resolve(ctx, name)?;
        let mut files: Vec<PathBuf> = resolved
            .known_hosts_files
            .iter()
            .chain(resolved.global_known_hosts_files.iter())
            .map(|raw| expand_home(raw))
            .collect();
        files.dedup();
        Ok(files)
    }

    /// The **user's own** files — the ones `rm` may write into.
    fn user_files(ctx: &Ctx, name: &str) -> Result<Vec<PathBuf>, String> {
        let resolved = resolve(ctx, name)?;
        Ok(resolved
            .known_hosts_files
            .iter()
            .map(|raw| expand_home(raw))
            .collect())
    }

    /// The file a new key is written to.
    ///
    /// It is the **verifier's** answer and not a second rule here: the window
    /// writes a trusted key to the first user file that is not `/dev/null`, and
    /// a command that wrote it somewhere else would put the key in one file and
    /// the window would look in another.
    fn write_target(ctx: &Ctx, resolved: &ResolvedHost) -> Result<PathBuf, String> {
        let store_known_hosts = store_known_hosts(ctx).map_err(|e| e.to_string())?;
        let verifier = KnownHostsVerifier::new(resolved, store_known_hosts, Arc::new(NoDecider));
        match verifier.write_file() {
            Some(f) => Ok(f.to_path_buf()),
            None => Err(format!(
                "✗ {}\n  {}\n  {}\n",
                crate::i18n::t("cmd.known-hosts.no-store"),
                crate::i18n::t("cmd.known-hosts.no-store-how"),
                crate::i18n::t("cmd.known-hosts.no-store-name")
            )),
        }
    }

    /// `ssh.store_known_hosts` — the switch that says whether a key may be
    /// written at all.
    fn store_known_hosts(ctx: &Ctx) -> Result<bool, crate::SettingsError> {
        // The settings come from **the one loader**, so that a `--profile` that
        // turns the store off turns it off here too.
        Ok(ctx
            .settings_lenient()?
            .bool_or_default("ssh.store_known_hosts"))
    }

    // ── the resolution ──────────────────────────────────────────────────────

    /// The host a name stands for, and the port.
    ///
    /// A name that is an alias in the ssh config is that alias's host and port;
    /// any other name is a host name with the default port. The two are the same
    /// code path: an alias the config does not know resolves to itself.
    fn resolve_host(ctx: &Ctx, name: &str, port: Option<u16>) -> Result<(String, u16), String> {
        let resolved = resolve(ctx, name)?;
        Ok((resolved.hostname.clone(), port.unwrap_or(resolved.port)))
    }

    /// The resolution of a name, from the ssh config.
    fn resolve(ctx: &Ctx, name: &str) -> Result<ResolvedHost, String> {
        let config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())?;
        let (parsed, opts) = crate::load_ssh_config(&config);
        Ok(resolve_with(&parsed, name, &opts))
    }
}
