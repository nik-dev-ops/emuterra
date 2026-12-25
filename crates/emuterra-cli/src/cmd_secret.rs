//! `emt secret ls|set|rm|unlock|get`.
//!
//! ## Why the command was renamed
//!
//! The old names — `password` and `pw` — stay as **visible aliases**, so a script
//! that says `emt password ls` keeps working and its author sees the new name in
//! `--help`.
//!
//! ## What is in the store
//!
//! **One** store, and it holds **two kinds** of secret:
//!
//! * a **password**, under `v1/{user}@{host}:{port}`;
//! * a **passphrase**, under `v1/passphrase:{fingerprint}` — the key's
//!   fingerprint and not the path it is in, so a **moved** key still finds its
//!   passphrase and a **rotated** one does not.
//!
//! `secret ls` lists **both**, and it says which is which. The keys only, never a
//! value.
//!
//! ## `secret get`
//!
//! A saved password is sometimes needed by **another program**, so `secret get`
//! exists — with the rules that keep it from leaking:
//!
//! * the value goes to **stdout** and only with an explicit **`--reveal`**;
//!   without it the command refuses (exit **2**) and says how;
//! * a **warning** goes to **stderr** when stdout is a terminal;
//! * the value never appears in a **log**, an **error**, a **`Debug`** or a
//!   **`--json`** document — so `--json` and `--reveal` cannot be combined;
//! * the store is opened the way `secret unlock` opens it.
//!
//! `askpass` stays the preferred way for a program that can call one: the answer
//! never touches the terminal's scrollback.
//!
//! ## A value is never printed
//!
//! Not in the human output, not in the JSON, not in an error message, and not
//! in a `Debug`. The store's `list()` returns **keys** and only keys — the
//! values are not in the model — and every command but `get` never asks for a
//! value at all.
//!
//! ## The `trust` feature
//!
//! The credential store is the OS keyring, and on Linux that is the whole
//! secret-service D-Bus stack: **96 packages** the fast CLI does not want. The
//! commands are behind the `trust` feature and the **shipped** build has it.

use crate::{Ctx, Output, SecretAction, EXIT_CONFIG};

/// The prefix a **passphrase** key carries.
///
/// The prefix is the store's own versioning (`v1/`) and the rest is the
/// fingerprint of the **key**, not of the file it is in.
pub const PASSPHRASE_PREFIX: &str = "v1/passphrase:";

/// What a secret is: a **password** of a host, or a **passphrase** of a key.
///
/// The two are told apart by the key's own prefix, and the answer is a **fact
/// about the key** — not a guess and not a second store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The password of a host: `v1/{user}@{host}:{port}`.
    Password,
    /// The passphrase of a private key: `v1/passphrase:{fingerprint}`.
    Passphrase,
}

impl Kind {
    /// The kind a key holds.
    pub fn of(user: &str) -> Kind {
        if user.starts_with(PASSPHRASE_PREFIX) {
            Kind::Passphrase
        } else {
            Kind::Password
        }
    }

    /// The word the listing prints.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Password => "password",
            Kind::Passphrase => "passphrase",
        }
    }
}

/// A secret value that was **revealed** on purpose.
///
/// `Debug` is written by hand and prints `«redacted»`: the value is on its way
/// to stdout, and a `Debug` of it would put it into a log, a test failure or a
/// panic message — the same reason `emuterra_secrets::Secret` writes its own.
#[derive(Clone, PartialEq, Eq)]
pub struct Revealed(String);

impl Revealed {
    /// The value itself — the **only** way out of this type.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Revealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("«redacted»")
    }
}

/// What `secret get` produced.
///
/// The value is a field of its own and **not** part of the [`Output`]: the
/// output's `Debug` is derived, and a derived one would print the value into
/// every test failure that mentions it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reveal {
    /// The value — `None` when the command refused or found nothing.
    pub value: Option<Revealed>,
    /// The messages for **stderr** (the warning when stdout is a terminal).
    pub stderr: String,
    /// The exit code.
    pub code: u8,
}

impl Reveal {
    /// A refusal: a message on stderr, no value, and a code.
    pub fn fault(message: impl Into<String>, code: u8) -> Self {
        Self {
            value: None,
            stderr: message.into(),
            code,
        }
    }

    /// The value, as the **bytes** that go to stdout.
    ///
    /// Exactly the value and **no newline**: a program that reads it gets the
    /// secret and nothing else, and a file it is written to holds the secret
    /// and nothing else.
    pub fn stdout(&self) -> String {
        match &self.value {
            Some(v) => v.expose().to_string(),
            None => String::new(),
        }
    }
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: SecretAction) -> u8 {
    match &action {
        SecretAction::Get {
            target,
            reveal,
            stdin,
            ..
        } => {
            let out = reveal_from(ctx, target, *reveal, *stdin);
            // The value goes to **stdout** and the messages to **stderr** —
            // and the value is written **raw**, with no newline of its own,
            // so that a program reading it gets the secret alone.
            if let Some(value) = &out.value {
                print!("{}", value.expose());
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
            if !out.stderr.is_empty() {
                eprint!("{}", out.stderr);
            }
            out.code
        }
        _ => output(ctx, action).print(),
    }
}

/// The command's output **without** printing it — the shape a test reads.
///
/// The store is the one the **product** uses, so what the command shows is what
/// the window would find. A test that must not touch the real keyring calls
/// [`output_with_store`] with a `MemoryStore` instead.
///
/// ## The store is **chosen**
///
/// `secrets.backend` names it: the OS keyring where the platform has one, the
/// encrypted vault file where it does not. The choice is made **once**, here,
/// and the sentence that says what happened goes to **standard error** — the
/// window puts the same sentence on its status strip.
///
/// The vault has to be **unlocked** before it can answer anything, and the
/// master password is read from the **terminal**: a reading command asks for a
/// vault that is there (`prepare_existing`), and only a writing one may create
/// one (`prepare`) — a listing must not leave a file behind on the person's
/// machine.
pub fn output(ctx: &Ctx, action: SecretAction) -> Output {
    #[cfg(feature = "trust")]
    {
        // The **master password** of the vault is read from the terminal — and
        // `--stdin` is the only way a pipe is accepted for it. Every action
        // carries the flag, because every action can be the one that unlocks
        // the vault.
        let from_stdin = from_stdin_of(&action);
        let unlocker = std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(from_stdin));
        let selected = crate::store::selected(ctx, unlocker);
        output_with_selected(ctx, action, &selected)
    }
    #[cfg(not(feature = "trust"))]
    {
        let _ = (ctx, action);
        not_built()
    }
}

/// Whether the action says `--stdin`.
#[cfg(feature = "trust")]
fn from_stdin_of(action: &SecretAction) -> bool {
    match action {
        SecretAction::Ls { stdin }
        | SecretAction::Rm { stdin, .. }
        | SecretAction::Set { stdin, .. }
        | SecretAction::Unlock { stdin }
        | SecretAction::Get { stdin, .. } => *stdin,
    }
}

/// The command with the **store the caller chose** — and the note about the
/// choice.
///
/// The seam: the store of the product is built from the settings and the
/// **terminal**, and a test cannot arrange either — the test process's stdin
/// is not a terminal, and a test that read the person's own vault would be a
/// test that changes the world. So the store is an argument here, and the test
/// gives it a vault of its own in a temporary directory.
#[cfg(feature = "trust")]
pub fn output_with_selected(
    ctx: &Ctx,
    action: SecretAction,
    selected: &crate::store::Selected,
) -> Output {
    let prepared = match &action {
        SecretAction::Set { .. } => selected.store.prepare(),
        _ => selected.store.prepare_existing(),
    };
    let mut out = match prepared {
        Ok(()) => match &action {
            // `unlock` reports the **backend**, and the backend is a fact about
            // the choice — not about the store's contents.
            SecretAction::Unlock { .. } => unlock(ctx, selected),
            _ => output_with_store(ctx, action, selected.store.as_ref()),
        },
        Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    if let Some(note) = &selected.note {
        // The note **first**: it is the reason for everything the command is
        // about to say about the store — and it is said even when the command
        // fails, because "the program chose the vault" is the fact the reader
        // needs in both cases. `--quiet` silences it: a note is a note and not
        // a fault.
        if !ctx.quiet {
            out.stderr = format!("{note}\n{}", out.stderr);
        }
    }
    out
}

/// The command with a store the caller chose.
///
/// This is the seam: the window and the CLI both use the product's store, and a
/// test uses a `MemoryStore` — the real one is a side effect on the user's
/// machine, and a test that wrote a secret into it would be a test that changes
/// the world.
#[cfg(feature = "trust")]
pub use trust::{output_with_store, output_with_store_reading};

/// The message of a build that does not have the commands.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "trust"))]
fn not_built() -> Output {
    Output::fault(
        format!(
            "✗ {}\n  {}\n  {}\n",
            crate::i18n::t("cmd.secret.not-built"),
            crate::i18n::t("cmd.secret.not-built-detail"),
            crate::i18n::t("cmd.secret.not-built-how")
        ),
        EXIT_CONFIG,
    )
}

/// The message of a build that does not have the commands — for `secret get`.
#[cfg(not(feature = "trust"))]
fn not_built_reveal() -> Reveal {
    Reveal::fault(
        format!(
            "✗ {}\n  {}\n  {}\n",
            crate::i18n::t("cmd.secret.not-built"),
            crate::i18n::t("cmd.secret.not-built-detail"),
            crate::i18n::t("cmd.secret.not-built-how")
        ),
        EXIT_CONFIG,
    )
}

#[cfg(feature = "trust")]
mod trust {
    use super::*;
    use crate::{EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
    use emuterra_secrets::{Secret, SecretError, SecretKey, SecretStore};

    /// The command with a store the caller chose.
    ///
    /// The seam: the window and the CLI both use the product's store, and a
    /// test uses a `MemoryStore`.
    pub fn output_with_store(ctx: &Ctx, action: SecretAction, store: &dyn SecretStore) -> Output {
        output_with_store_reading(
            ctx,
            action,
            store,
            &mut std::io::stdin(),
            stdin_is_a_terminal(),
        )
    }

    /// The command with a store the caller chose **and** the place the password
    /// comes from.
    ///
    /// The two extra arguments are the two facts the reading depends on:
    /// **where** the bytes come from and **whether** that place is a
    /// terminal. A test cannot arrange either for the real standard input —
    /// the test process's stdin is not a terminal, and a test that only proved
    /// the refusal would never prove the reading.
    pub fn output_with_store_reading<R: std::io::Read>(
        ctx: &Ctx,
        action: SecretAction,
        store: &dyn SecretStore,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        match action {
            SecretAction::Ls { .. } => ls(ctx, store),
            SecretAction::Rm { target, .. } => rm(ctx, store, &target),
            SecretAction::Set { target, stdin } => {
                set(ctx, store, &target, stdin, input, is_terminal)
            }
            // `unlock` and `get` do not go through this seam: `unlock` needs the
            // **backend** and `get` needs a place of its own for the value.
            SecretAction::Unlock { .. } => Output::fault(
                format!(
                    "✗ {}\n",
                    crate::i18n::t_with("cmd.secret.needs-store", &[("command", "unlock")])
                ),
                EXIT_CONFIG,
            ),
            SecretAction::Get { .. } => Output::fault(
                format!(
                    "✗ {}\n",
                    crate::i18n::t_with("cmd.secret.needs-store", &[("command", "get")])
                ),
                EXIT_CONFIG,
            ),
        }
    }

    /// Saves the password of a host.
    ///
    /// The **value** goes into the store and is never printed: the output
    /// names the **key** it was saved under, and that is all.
    fn set<R: std::io::Read>(
        ctx: &Ctx,
        store: &dyn SecretStore,
        target: &str,
        from_stdin: bool,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        let key = match resolve_key(ctx, target) {
            Ok(k) => k,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };
        // The question names the **key** the password is for — never a value —
        // and it is said because the reader turns the echo off while it reads:
        // typing that does not come back to the screen is a wait that has to be
        // named.
        let password = match read_the_password(
            input,
            from_stdin,
            is_terminal,
            &crate::i18n::t_with("cmd.secret.password-prompt", &[("name", &key.user)]),
        ) {
            Ok(p) => p,
            Err(message) => return Output::fault(format!("✗ {message}"), EXIT_USAGE),
        };
        if password.is_empty() {
            return Output::fault(
                format!("✗ {}\n", crate::i18n::t("cmd.secret.password-empty")),
                EXIT_USAGE,
            );
        }
        if let Err(e) = store.set(&key, &Secret::new(password)) {
            return store_fault(&e);
        }

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "saved": key.user,
                        "store": store.display_name(),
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
                    "cmd.secret.password-saved",
                    &[("name", &key.user), ("where", store.display_name()),],
                )
            ),
            EXIT_OK,
        )
    }

    /// Reads the password, from the terminal or from the pipe.
    ///
    /// ## The four rules
    ///
    /// * a **pipe** on standard input, unless `--stdin` says so;
    /// * an **empty** password (the caller checks that);
    /// * and — by the parser's own shape — a password on the **command line**,
    ///   which never reaches this function;
    /// * and the terminal's **echo off** while it is read, with the question said
    ///   first.
    fn read_the_password<R: std::io::Read>(
        input: &mut R,
        from_stdin: bool,
        is_terminal: bool,
        question: &str,
    ) -> Result<String, String> {
        // The **reading** is the CLI's own (`crate::store::read_a_secret_typed`),
        // so the master password of the vault and the password of a host are read
        // by the same code, refuse the same things, and turn the echo off the
        // same way — one guard, in one place, on the reader both of them use.
        crate::store::read_a_secret_typed(input, from_stdin, is_terminal, "password", question)
    }

    /// Whether the process's standard input is a terminal.
    fn stdin_is_a_terminal() -> bool {
        use std::io::IsTerminal;
        std::io::stdin().is_terminal()
    }

    /// Lists what is in the store — the **keys** and what each of them holds.
    ///
    /// The two kinds are told apart by the key's own prefix, and the listing
    /// **says** which is which: a person reading a list of keys has to be able
    /// to tell a passphrase from a password.
    fn ls(ctx: &Ctx, store: &dyn SecretStore) -> Output {
        let keys = match store.list() {
            Ok(k) => k,
            Err(e) => return store_fault(&e),
        };

        if ctx.json {
            let list: Vec<serde_json::Value> = keys
                .iter()
                .map(|k| serde_json::Value::String(k.user.clone()))
                .collect();
            let passphrases: Vec<serde_json::Value> = keys
                .iter()
                .filter(|k| Kind::of(&k.user) == Kind::Passphrase)
                .map(|k| serde_json::Value::String(k.user.clone()))
                .collect();
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "keys": list,
                        "passphrases": passphrases,
                        "store": store.display_name(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        if keys.is_empty() {
            return Output {
                stdout: format!(
                    "{}\n",
                    crate::i18n::t_with("cmd.secret.none", &[("where", store.display_name())])
                ),
                stderr: String::new(),
                code: EXIT_OK,
            };
        }

        let mut out = String::new();
        out.push_str(&format!(
            "{}\n\n",
            crate::i18n::t_counted(
                [
                    "cmd.secret.count.one",
                    "cmd.secret.count.few",
                    "cmd.secret.count.many",
                ],
                keys.len(),
                &[
                    ("count", &keys.len().to_string()),
                    ("where", store.display_name()),
                ],
            )
        ));
        for k in &keys {
            out.push_str(&format!(
                "  {:<40} {}\n",
                k.user,
                Kind::of(&k.user).as_str()
            ));
        }
        Output::data(out, EXIT_OK)
    }

    fn rm(ctx: &Ctx, store: &dyn SecretStore, target: &str) -> Output {
        let key = match resolve_key(ctx, target) {
            Ok(k) => k,
            Err(message) => return Output::fault(message, EXIT_CONFIG),
        };
        // "There is nothing to remove" and "the removal failed" are different
        // facts, and the stores do not tell them apart: `delete` on a key that
        // is not there succeeds. So the **existence** is asked first — and the
        // answer is a key, never a value, so nothing secret is read.
        match store.get(&key) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n",
                        crate::i18n::t_with("cmd.secret.not-found", &[("name", &key.user)]),
                        crate::i18n::t("cmd.secret.list-hint")
                    ),
                    EXIT_NOT_FOUND,
                )
            }
            Err(e) => return store_fault(&e),
        }
        match store.delete(&key) {
            Ok(()) => {}
            Err(SecretError::NotFound) => {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n",
                        crate::i18n::t_with("cmd.secret.not-found", &[("name", &key.user)]),
                        crate::i18n::t("cmd.secret.list-hint")
                    ),
                    EXIT_NOT_FOUND,
                )
            }
            Err(e) => return store_fault(&e),
        }

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": key.user,
                        "store": store.display_name(),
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
                    "cmd.secret.removed",
                    &[("name", &key.user), ("where", store.display_name()),],
                )
            ),
            EXIT_OK,
        )
    }

    /// The key a name stands for.
    ///
    /// A `v1/…` string **is** the key; anything else is an alias in the ssh
    /// config, and the alias says which user, which host and which port the
    /// password belongs to. The alias is the same one the window used, so the
    /// key it produced is the key this removes.
    pub fn resolve_key(ctx: &Ctx, target: &str) -> Result<SecretKey, String> {
        if target.starts_with("v1/") {
            return Ok(SecretKey {
                service: emuterra_secrets::SERVICE_SSH.to_string(),
                user: target.to_string(),
            });
        }
        let config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())?;
        let (parsed, opts) = crate::load_ssh_config(&config);
        let resolved = emuterra_sshconf::resolve_with(&parsed, target, &opts);
        if resolved.hostname.is_empty() {
            return Err(format!(
                "✗ {}\n  {}\n",
                crate::i18n::t_with("cmd.secret.unknown-target", &[("target", target)]),
                crate::i18n::t("cmd.secret.key-shape")
            ));
        }
        Ok(SecretKey::ssh(
            &resolved.hostname,
            resolved.port,
            &resolved.user,
        ))
    }

    /// The message of a store that cannot answer.
    ///
    /// "your system has no credential store" and "there is nothing stored" are
    /// different facts and they send a reader to different places, so they are
    /// different messages.
    fn store_fault(e: &SecretError) -> Output {
        Output::fault(
            format!(
                "✗ {}\n",
                crate::i18n::fault_sentence(e.sentence(), &e.to_string())
            ),
            EXIT_CONFIG,
        )
    }

    /// The message of a store that cannot answer — for `secret get`.
    pub fn store_fault_reveal(e: &SecretError) -> Reveal {
        Reveal::fault(
            format!(
                "✗ {}\n",
                crate::i18n::fault_sentence(e.sentence(), &e.to_string())
            ),
            EXIT_CONFIG,
        )
    }
}

/// Reports the **backend** the store is in, and opens it.
///
/// The unlock lasts for **this command**: there is no daemon behind it yet,
/// so a program that wants the store open for longer asks for it itself —
/// `askpass` is the way a program gets a password.
#[cfg(feature = "trust")]
fn unlock(ctx: &Ctx, selected: &crate::store::Selected) -> Output {
    let backend = match selected.backend {
        emuterra_secrets::backend::Backend::Keyring => "keyring",
        emuterra_secrets::backend::Backend::Vault => "vault",
    };
    // The **path** is the vault's, and the vault's path is printed only when
    // the vault **is** the store: a line that names a file the keyring does
    // not use is a line that sends a reader to the wrong place.
    let path = match selected.backend {
        emuterra_secrets::backend::Backend::Vault => {
            Some(crate::store::vault_path(ctx).display().to_string())
        }
        emuterra_secrets::backend::Backend::Keyring => None,
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "backend": backend,
                    "path": path,
                    "unlocked": true,
                }))
                .unwrap_or_default()
            ),
            crate::EXIT_OK,
        );
    }
    let mut out = format!("store    {backend}\n");
    if let Some(path) = &path {
        out.push_str(&format!("path     {path}\n"));
    }
    out.push_str(&format!(
        "{}\nnote     {}\n",
        crate::i18n::t("cmd.secret.unlocked"),
        crate::i18n::t("cmd.secret.unlock-note")
    ));
    Output::data(out, crate::EXIT_OK)
}

/// `secret get` — the value, **only** when it was asked for explicitly.
///
/// The rules are the owner's and each of them is a refusal:
///
/// * **no `--reveal`** → exit **2**, and the value stays in the store;
/// * **`--json`** → exit **2**, because a JSON document never carries a
///   secret;
/// * **no such key** → exit **5**;
/// * and the value goes to **stdout** and nowhere else.
#[cfg(feature = "trust")]
fn reveal_from(ctx: &Ctx, target: &str, reveal: bool, stdin: bool) -> Reveal {
    // The refusals come **before** the store is touched: a command that says
    // "no" must not ask the keyring a question first.
    if let Some(refusal) = refusal_of(ctx, reveal) {
        return refusal;
    }
    let unlocker = std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(stdin));
    let selected = crate::store::selected(ctx, unlocker);
    if let Err(e) = selected.store.prepare_existing() {
        return Reveal::fault(format!("✗ {e}\n"), crate::EXIT_CONFIG);
    }
    get_with_store(
        ctx,
        target,
        reveal,
        &*selected.store,
        stdout_is_a_terminal(),
        selected.note.as_deref(),
    )
}

/// The refusals of a `get` — **one** function, so that the two paths that
/// answer the question (the product's store and the test's) cannot disagree.
///
/// * **`--json`** → a JSON document never carries a secret;
/// * **no `--reveal`** → the value stays in the store.
#[cfg(feature = "trust")]
fn refusal_of(ctx: &Ctx, reveal: bool) -> Option<Reveal> {
    if ctx.json {
        return Some(Reveal::fault(
            format!(
                "✗ {}\n  {}\n",
                crate::i18n::t("cmd.secret.json-never-carries"),
                crate::i18n::t("cmd.secret.json-never-carries-hint")
            ),
            crate::EXIT_USAGE,
        ));
    }
    if !reveal {
        return Some(Reveal::fault(
            format!(
                "✗ {}\n  {}\n  {}\n",
                crate::i18n::t("cmd.secret.needs-reveal"),
                crate::i18n::t("cmd.secret.needs-reveal-hint"),
                crate::i18n::t("cmd.secret.askpass-hint")
            ),
            crate::EXIT_USAGE,
        ));
    }
    None
}

/// `secret get` over a store the caller chose.
///
/// The seam: the **store** is an argument (a test uses a `MemoryStore` — the
/// real keyring is a side effect on the user's machine), and so is **whether
/// stdout is a terminal** (a test cannot arrange the real standard output).
#[cfg(feature = "trust")]
pub fn get_with_store(
    ctx: &Ctx,
    target: &str,
    reveal: bool,
    store: &dyn emuterra_secrets::SecretStore,
    stdout_is_a_terminal: bool,
    note: Option<&str>,
) -> Reveal {
    if let Some(refusal) = refusal_of(ctx, reveal) {
        return refusal;
    }
    let key = match trust::resolve_key(ctx, target) {
        Ok(k) => k,
        Err(message) => return Reveal::fault(message, crate::EXIT_CONFIG),
    };
    let value = match store.get(&key) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return Reveal::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t_with("cmd.secret.not-found", &[("name", &key.user)]),
                    crate::i18n::t("cmd.secret.list-hint")
                ),
                crate::EXIT_NOT_FOUND,
            )
        }
        Err(e) => return trust::store_fault_reveal(&e),
    };
    // The warning is on **stderr** and only when stdout is a terminal: a
    // program that reads the value does not need to be warned, and a person
    // who is looking at a terminal does.
    let mut stderr = String::new();
    if stdout_is_a_terminal {
        stderr.push_str(&format!(
            "{}\n",
            crate::i18n::t("cmd.secret.printed-warning")
        ));
    }
    if let Some(note) = note {
        if !ctx.quiet {
            stderr.push_str(note);
            stderr.push('\n');
        }
    }
    Reveal {
        value: Some(Revealed(value.expose().to_string())),
        stderr,
        code: crate::EXIT_OK,
    }
}

/// `secret get` in a build that does not have the commands.
#[cfg(not(feature = "trust"))]
fn reveal_from(_ctx: &Ctx, _target: &str, _reveal: bool, _stdin: bool) -> Reveal {
    not_built_reveal()
}

/// Whether the process's standard output is a terminal.
#[cfg(feature = "trust")]
fn stdout_is_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
}
