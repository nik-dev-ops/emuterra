//! `emt vault init|status|passwd|remember|forget`.
//!
//! ## What this is for
//!
//! The vault is the credential store of the machines that have **no OS
//! keyring**: a headless Linux, a container, a session without a Secret Service.
//! It is a file, encrypted with a **master password**, and these three commands
//! are the shell's half of it:
//!
//! * `vault init` — create it, with the master password asked for **twice**;
//! * `vault status` — where it is, whether it exists, and how many entries it
//!   holds (**keys, never values**);
//! * `vault passwd` — change the master password.
//!
//! ## What is **never** printed
//!
//! Not a value, and not the master password: the entries are the
//! `v1/user@host:port` **identifiers**, and the master password is read from the
//! terminal and lives in memory only.
//!
//! ## The three refusals of the master password
//!
//! The same as `password set`: never on the command line, never from a pipe
//! unless `--stdin` says so, and from the terminal otherwise.

use crate::{Ctx, Output, VaultAction, EXIT_CONFIG};

#[cfg(feature = "trust")]
use crate::{EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

#[cfg(feature = "trust")]
use crate::store::{self, TtyUnlocker};

#[cfg(feature = "trust")]
use std::sync::Arc;

#[cfg(feature = "trust")]
use emuterra_secrets::{Ask, SecretStore, VaultError, VaultStore, VaultUnlocker};

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: VaultAction) -> u8 {
    output(ctx, action).print()
}

/// The command's output **without** printing it — the shape a test reads.
#[cfg(feature = "trust")]
pub fn output(ctx: &Ctx, action: VaultAction) -> Output {
    let unlocker: Arc<dyn VaultUnlocker> =
        Arc::new(TtyUnlocker::from_stdin_with(from_stdin_of(&action)));
    // `status` is a question about the file, and the master password only buys
    // the entry count: with no terminal and no `--stdin` there is nobody to ask,
    // so it reports the file and says the count is locked instead of failing.
    if let VaultAction::Status { stdin } = &action {
        // A remembered master password needs nobody to ask.
        let remembered =
            remember_on(ctx) && emuterra_secrets::remember::is_remembered(&store::vault_path(ctx));
        if !*stdin && !remembered && !store::stdin_is_a_terminal() {
            return status_with(ctx, None);
        }
    }
    output_with(ctx, action, unlocker)
}

/// The message of a build that does not have the commands.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "trust"))]
pub fn output(ctx: &Ctx, action: VaultAction) -> Output {
    let _ = (ctx, action);
    Output::fault(
        "✗ this build of Emuterra has no `vault` command\n  \
         this installation does not include it\n  \
         install the full release of emuterra\n",
        EXIT_CONFIG,
    )
}

/// Whether the action says `--stdin`.
#[cfg(feature = "trust")]
fn from_stdin_of(action: &VaultAction) -> bool {
    match action {
        VaultAction::Init { stdin }
        | VaultAction::Status { stdin }
        | VaultAction::Passwd { stdin }
        | VaultAction::Remember { stdin } => *stdin,
        VaultAction::Forget => false,
    }
}

/// The command with the unlocker the caller chose.
///
/// The seam: the master password comes from the **terminal**, and a test cannot
/// arrange the real standard input — the test process's stdin is not a
/// terminal. So the unlocker is an argument, and the test gives it a scripted
/// answer.
#[cfg(feature = "trust")]
pub fn output_with(ctx: &Ctx, action: VaultAction, unlocker: Arc<dyn VaultUnlocker>) -> Output {
    match action {
        VaultAction::Init { .. } => init(ctx, unlocker),
        VaultAction::Status { .. } => status_with(ctx, Some(unlocker)),
        VaultAction::Passwd { .. } => passwd(ctx, unlocker),
        VaultAction::Remember { .. } => remember(ctx, unlocker),
        VaultAction::Forget => forget(ctx),
    }
}

/// `secrets.vault.remember`, from the person's settings.
#[cfg(feature = "trust")]
fn remember_on(ctx: &Ctx) -> bool {
    ctx.settings_lenient()
        .unwrap_or_default()
        .bool_or_default("secrets.vault.remember")
}

/// Writes `secrets.vault.remember`; the error is a sentence for the output.
#[cfg(feature = "trust")]
fn write_remember(ctx: &Ctx, on: bool) -> Result<(), String> {
    let Some(path) = ctx.settings_path.clone() else {
        return Err("there is no settings file to record secrets.vault.remember in".into());
    };
    emuterra_session::Settings::update(
        &path,
        "secrets.vault.remember",
        if on { "true" } else { "false" },
    )
    .map_err(|e| e.to_string())
}

/// Seals the master password on this computer.
///
/// The master password is **checked** against the vault before it is sealed:
/// a remembered wrong password would only be forgotten at the next start.
#[cfg(feature = "trust")]
fn remember(ctx: &Ctx, unlocker: Arc<dyn VaultUnlocker>) -> Output {
    let path = store::vault_path(ctx);
    if !path.exists() {
        return Output::fault(
            format!(
                "✗ there is no vault at {}\n  create one first: emt vault init\n",
                path.display()
            ),
            EXIT_NOT_FOUND,
        );
    }
    let sealer = match emuterra_secrets::remember::platform_sealer() {
        Ok(sealer) => sealer,
        Err(why) => {
            return Output::fault(
                format!(
                    "✗ this computer cannot remember the master password: the OS keyring is \
                     not available ({why})\n  nothing was stored; the vault keeps asking\n"
                ),
                EXIT_CONFIG,
            )
        }
    };
    let master = match unlocker.ask(&path, Ask::Unlock, None) {
        Ok(answer) => answer.master,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
    };
    if let Err(e) = emuterra_secrets::Vault::open(&path, Some(master.expose())) {
        return Output::fault(format!("✗ {}\n", vault_fault(&e)), EXIT_CONFIG);
    }
    if let Err(e) = emuterra_secrets::remember::seal(&path, &master, &*sealer) {
        return Output::fault(
            format!("✗ the master password was not remembered: {e}\n"),
            EXIT_CONFIG,
        );
    }
    if let Err(e) = write_remember(ctx, true) {
        let _ = emuterra_secrets::remember::forget(&path, Some(&*sealer));
        return Output::fault(
            format!("✗ the master password was not remembered: {e}\n"),
            EXIT_CONFIG,
        );
    }
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "path": path.display().to_string(),
                    "remembered": true,
                }))
                .unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(
        format!(
            "✓ the master password of {} is remembered on this computer\n  \
             any program running as this user can unseal it; `emt vault forget` removes it\n",
            path.display()
        ),
        EXIT_OK,
    )
}

/// Forgets the remembered master password and turns the switch off.
#[cfg(feature = "trust")]
fn forget(ctx: &Ctx) -> Output {
    let path = store::vault_path(ctx);
    let sealer = emuterra_secrets::remember::platform_sealer().ok();
    let removed = match emuterra_secrets::remember::forget(&path, sealer.as_deref()) {
        Ok(removed) => removed,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    if let Err(e) = write_remember(ctx, false) {
        return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
    }
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "path": path.display().to_string(),
                    "remembered": false,
                    "removed": removed,
                }))
                .unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(
        if removed {
            format!(
                "✓ the remembered master password of {} was forgotten\n",
                path.display()
            )
        } else {
            format!(
                "✓ no master password was remembered for {}\n",
                path.display()
            )
        },
        EXIT_OK,
    )
}

/// Creates the vault.
///
/// The master password is asked for **twice** — the unlocker does it, because
/// the CLI has a terminal and not a panel.
///
/// A vault that **already exists** is not replaced: `vault.dat` does not
/// rotate and this program keeps no backup copy of it, so overwriting it would
/// lose every password in it.
#[cfg(feature = "trust")]
fn init(ctx: &Ctx, unlocker: Arc<dyn VaultUnlocker>) -> Output {
    let path = store::vault_path(ctx);
    if path.exists() {
        return Output::fault(
            format!(
                "✗ a vault already exists at {}\n  \
                 it is not replaced: the vault keeps no backup copy, so overwriting it \
                 would lose every password in it\n  \
                 open it instead (emt vault status), or move it aside under another name\n",
                path.display()
            ),
            EXIT_CONFIG,
        );
    }
    let store = VaultStore::new(
        path.clone(),
        emuterra_secrets::SERVICE_SSH,
        unlocker.clone(),
    );
    if let Err(e) = store.prepare() {
        return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
    }
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "created": path.display().to_string(),
                    "entries": store.entries().unwrap_or(0),
                }))
                .unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(
        format!("✓ the vault was created at {}\n", path.display()),
        EXIT_OK,
    )
}

/// The vault: where it is, whether it exists, and how many entries it holds.
///
/// The count needs the master password — the file is encrypted — so it is
/// asked for on the terminal. A vault that is **not there** is reported
/// without a question: there is nothing to unlock.
#[cfg(feature = "trust")]
fn status_with(ctx: &Ctx, unlocker: Option<Arc<dyn VaultUnlocker>>) -> Output {
    let path = store::vault_path(ctx);
    let exists = path.exists();
    // `None` = the count is locked: there is no one to ask for the password.
    let mut count: Option<usize> = Some(0);
    if exists {
        match unlocker {
            Some(unlocker) => {
                let store = VaultStore::new(
                    path.clone(),
                    emuterra_secrets::SERVICE_SSH,
                    unlocker.clone(),
                )
                .with_remember(
                    emuterra_secrets::remember::platform_sealer().ok(),
                    remember_on(ctx),
                );
                match store.prepare_existing() {
                    Ok(()) => count = Some(store.entries().unwrap_or(0)),
                    Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
                }
            }
            None => count = None,
        }
    }
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "path": path.display().to_string(),
                    "exists": exists,
                    "entries": count,
                    "locked": count.is_none(),
                    "remembered": emuterra_secrets::remember::is_remembered(&path),
                }))
                .unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(
        format!(
            "vault   {}\nexists  {}\nentries {}\nremembered {}\n",
            path.display(),
            if exists { "yes" } else { "no" },
            match count {
                Some(n) => n.to_string(),
                None => "locked (run it on a terminal, or pass --stdin, to count them)".to_string(),
            },
            if emuterra_secrets::remember::is_remembered(&path) {
                "yes"
            } else {
                "no"
            }
        ),
        EXIT_OK,
    )
}

/// Changes the master password.
///
/// The **old** master password opens the vault and the **new** one is asked
/// for twice. Every entry is re-encrypted under a new key; the format of the
/// file does not change.
#[cfg(feature = "trust")]
fn passwd(ctx: &Ctx, unlocker: Arc<dyn VaultUnlocker>) -> Output {
    let path = store::vault_path(ctx);
    if !path.exists() {
        return Output::fault(
            format!(
                "✗ there is no vault at {}\n  create one first: emt vault init\n",
                path.display()
            ),
            EXIT_NOT_FOUND,
        );
    }
    let old = match unlocker.ask(&path, Ask::Unlock, None) {
        Ok(answer) => answer.master,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
    };
    let new = match unlocker.ask(&path, Ask::Create, None) {
        Ok(answer) => answer,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
    };
    match emuterra_secrets::backend::rekey(&path, old.expose(), new.master.expose()) {
        Ok(()) => {
            // The new vault has a new salt: a remembered copy is re-sealed
            // under the new master password, or dropped if that fails (R7).
            if emuterra_secrets::remember::is_remembered(&path) {
                let sealer = emuterra_secrets::remember::platform_sealer().ok();
                let resealed = sealer.as_deref().is_some_and(|sealer| {
                    emuterra_secrets::remember::seal(&path, &new.master, sealer).is_ok()
                });
                if !resealed {
                    let _ = emuterra_secrets::remember::forget(&path, sealer.as_deref());
                }
            }
            if ctx.json {
                return Output::data(
                    format!(
                        "{}\n",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "path": path.display().to_string(),
                            "master_changed": true,
                        }))
                        .unwrap_or_default()
                    ),
                    EXIT_OK,
                );
            }
            Output::data(
                format!("✓ the master password of {} was changed\n", path.display()),
                EXIT_OK,
            )
        }
        Err(e) => Output::fault(format!("✗ {}\n", vault_fault(&e)), EXIT_CONFIG),
    }
}

/// The message of a vault that would not open.
///
/// The **wrong master password** is its own message and not "no password
/// stored": the two send a person to completely different places. The vault's
/// own text is longer and honest about what a keyed tag cannot tell (a wrong
/// password and a changed file look the same), and it is kept after the first
/// sentence.
#[cfg(feature = "trust")]
fn vault_fault(e: &VaultError) -> String {
    match e {
        VaultError::Unauthenticated => {
            "wrong master password — the vault at the path did not authenticate under it\n  \
             (a keyed tag cannot tell a wrong password from a changed file, so check the \
             password first; if it is right, no entry in the file can be read)"
                .to_string()
        }
        other => other.to_string(),
    }
}
