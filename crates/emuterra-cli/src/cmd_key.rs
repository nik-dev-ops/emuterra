//! `emt key rotate <alias> [--keep-old] [--type T] [--key K]`.
//!
//! ## What it does
//!
//! The **same** five steps the window's *Rotate key…* dialog runs, and the
//! **same** rule that makes the feature safe: **no step can lock the person
//! out of their own server.** The old key is removed from the server's
//! `authorized_keys` only after the new one has authenticated on a second,
//! separate connection, and the person's `~/.ssh/config` is **never** edited —
//! the new key is recorded in the host's **bookmark**.
//!
//! ## The steps are printed **as they happen**
//!
//! The rotation takes seconds — two connections and a file rewrite on the
//! server — and a person watching a terminal wants to see which step it is on.
//! So the progress goes to **stderr** and the result goes to **stdout**
//! ("stdout = data").
//!
//! ## The exit code is chosen from the **kind** of failure
//!
//! [`emuterra_core::rotate::RotationErrorKind`] says whether the server
//! **refused** the new key or could not be **reached**, and the two have
//! different codes. Nothing here matches on the English of a message.
//!
//! ## The `trust` feature
//!
//! The rotation needs the SSH stack and the credential store, so the command
//! is behind the `trust` feature and the **shipped** build has it — the same
//! arrangement as `known-hosts` and `password`.

use crate::{Ctx, KeyAction, Output, EXIT_CONFIG};

/// Runs the command and prints what it produced.
///
/// The **steps are printed as they happen** — a rotation takes seconds and a
/// person watching a terminal wants to see which step it is on — and the
/// result is printed at the end.
pub fn run(ctx: &Ctx, action: KeyAction) -> u8 {
    #[cfg(feature = "trust")]
    {
        // `key generate` touches **no** credential store: it writes a key on
        // this machine and asks for nothing but a passphrase. So it does not
        // go through the store's selection — a command that unlocked the
        // vault to make a key would ask for the master password of a file it
        // never touches.
        if matches!(&action, KeyAction::Generate { .. }) {
            return trust::generate::run(ctx, &action);
        }
        trust::run(ctx, action)
    }
    #[cfg(not(feature = "trust"))]
    {
        output(ctx, action).print()
    }
}

/// The command's output **without** printing it — the shape a test reads.
pub fn output(ctx: &Ctx, action: KeyAction) -> Output {
    #[cfg(feature = "trust")]
    {
        if matches!(&action, KeyAction::Generate { .. }) {
            return trust::generate::output(ctx, &action);
        }
        trust::output(ctx, action)
    }
    #[cfg(not(feature = "trust"))]
    {
        let _ = (ctx, action);
        not_built()
    }
}

/// The command's output **without** printing it, with the **reader** and the
/// answer to "is this a terminal" given.
///
/// The seam a test uses for `key generate`: the passphrase is read from
/// somewhere, and a test cannot arrange the real standard input.
#[cfg(feature = "trust")]
pub use trust::generate::output_with_reading;

/// The message of a build that does not have the command.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(feature = "trust")]
pub use trust::{output_with_store, output_with_store_reading, TerminalAsker};

#[cfg(not(feature = "trust"))]
fn not_built() -> Output {
    Output::fault(
        "✗ this build of Emuterra has no `key` command\n  \
         this installation does not include it\n  \
         install the full release of emuterra\n",
        EXIT_CONFIG,
    )
}

#[cfg(feature = "trust")]
pub(crate) mod trust {
    use super::*;
    use crate::{EXIT_AUTH, EXIT_CONNECT, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
    use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
    use emuterra_core::key_scope::{
        self, effective_key, folder_status, FolderStatus, KeyChoice, KeyScope, KeyTarget,
        MemberState, Operation,
    };
    use emuterra_core::password::{PasswordAnswer, PasswordAsker, PasswordQuestion, SessionCache};
    use emuterra_core::rotate::{
        install, rotate, HostKeyVerifier, KeyType, RotationContext, RotationError,
        RotationErrorKind, RotationPlan, RotationReport, Step, StepResult,
    };
    use emuterra_secrets::{Secret, SecretStore};
    use emuterra_session::bookmarks::{Bookmark, BookmarkStore, FolderKey};
    use emuterra_sshconf::ResolvedHost;
    use std::io::Read;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    /// Where the progress goes, as it happens.
    ///
    /// A **shared, locked** sink and not a plain `&mut dyn FnMut`: the
    /// rotation's observer is a `&dyn Fn`, so it cannot capture a `&mut`
    /// — and the two callers want two different things (a terminal that shows
    /// each step as it happens, and a test that reads the bytes afterwards).
    pub(crate) type Progress = Arc<Mutex<dyn FnMut(String) + Send>>;

    /// How the command reads a password, when it has to ask for one.
    ///
    /// ## Why this is a value and not three parameters
    ///
    /// Because the two facts travel together: the **bytes** and the answer to
    /// "is this place a terminal". A reader without the second fact cannot be
    /// used safely — a pipe must not be read unless the person said so — and a
    /// test cannot arrange either for the real standard input.
    struct Asking {
        /// Where the bytes come from.
        input: Box<dyn Read + Send>,
        /// Whether that place is a terminal.
        is_terminal: bool,
        /// Whether the person said `--stdin`: the only way a pipe is read.
        from_stdin: bool,
        /// Whether the person said `--remember`.
        remember: bool,
    }

    impl Asking {
        /// The asking the **product** does: the real standard input, and the
        /// real answer to "is it a terminal".
        fn real(action: &KeyAction) -> Self {
            Self {
                input: Box::new(std::io::stdin()),
                is_terminal: crate::store::stdin_is_a_terminal(),
                from_stdin: action.stdin(),
                remember: action.remember().unwrap_or(false),
            }
        }
    }

    /// The command, with the progress **printed** as it happens.
    pub fn run(ctx: &Ctx, action: KeyAction) -> u8 {
        let progress: Progress = Arc::new(Mutex::new(|line: String| {
            // A script that reads stdout gets the result and nothing else.
            eprintln!("{line}");
        }));
        // The store is `secrets.backend`'s choice: the OS keyring, or the
        // vault file, whose master password is read from the terminal — the
        // same selection `emt password` makes. `--stdin` is the only
        // way a **pipe** is accepted for it.
        let selected = crate::store::selected(
            ctx,
            std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(action.stdin())),
        );
        // The note about the store is a **note**: `--quiet` leaves stderr
        // empty, because a person who asked for quiet asked for no messages.
        if let Some(note) = &selected.note {
            if !ctx.quiet {
                eprintln!("{note}");
            }
        }
        let asking = Asking::real(&action);
        let out = execute(ctx, action, &progress, selected.store, asking);
        out.print()
    }

    /// The command, with the progress collected instead of printed.
    pub fn output(ctx: &Ctx, action: KeyAction) -> Output {
        let asking = Asking::real(&action);
        let store = crate::store::selected(
            ctx,
            std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(action.stdin())),
        )
        .store;
        output_with_asking(ctx, action, store, asking)
    }

    /// [`output`] with the **password store** given — the seam a test uses
    /// with a `MemoryStore`, because the product's store is the OS keyring
    /// and a test that read or wrote it would change the person's machine.
    pub fn output_with_store(ctx: &Ctx, action: KeyAction, store: Arc<dyn SecretStore>) -> Output {
        let asking = Asking::real(&action);
        output_with_asking(ctx, action, store, asking)
    }

    /// The command with the store, the **reader** and the answer to "is this
    /// a terminal" all given.
    ///
    /// The two extra facts are the ones the reading depends on: **where** the
    /// bytes come from, and **whether** that place is a terminal. A test
    /// cannot arrange either for the real standard input — the test process's
    /// standard input is not a terminal — and a test that only proved the
    /// refusal would never prove the reading.
    pub fn output_with_store_reading(
        ctx: &Ctx,
        action: KeyAction,
        store: Arc<dyn SecretStore>,
        input: Box<dyn Read + Send>,
        is_terminal: bool,
    ) -> Output {
        let asking = Asking {
            input,
            is_terminal,
            from_stdin: action.stdin(),
            remember: action.remember().unwrap_or(false),
        };
        output_with_asking(ctx, action, store, asking)
    }

    /// The command's own output, with the progress collected.
    fn output_with_asking(
        ctx: &Ctx,
        action: KeyAction,
        store: Arc<dyn SecretStore>,
        asking: Asking,
    ) -> Output {
        let buffer = Arc::new(Mutex::new(String::new()));
        let sink_buffer = Arc::clone(&buffer);
        let progress: Progress = Arc::new(Mutex::new(move |line: String| {
            let mut text = sink_buffer.lock().unwrap_or_else(|p| p.into_inner());
            text.push_str(&line);
            text.push('\n');
        }));
        let out = execute(ctx, action, &progress, store, asking);
        let progress_text = buffer.lock().unwrap_or_else(|p| p.into_inner()).clone();
        Output {
            stdout: out.stdout,
            stderr: format!("{progress_text}{}", out.stderr),
            code: out.code,
        }
    }

    /// The command's own work.
    fn execute(
        ctx: &Ctx,
        action: KeyAction,
        progress: &Progress,
        store: Arc<dyn SecretStore>,
        asking: Asking,
    ) -> Output {
        // `key generate` needs **no** credential store, and it is answered
        // before the store is touched — the arm is the same work the entry
        // points do, so a caller that reaches `execute` with a `Generate` gets
        // the same answer and not a different one.
        if matches!(&action, KeyAction::Generate { .. }) {
            let asking = asking;
            return generate::output_with_reading(ctx, &action, asking.input, asking.is_terminal);
        }
        if let KeyAction::Remote { action } = action {
            let credentials = crate::cmd_key_remote::Credentials {
                input: asking.input,
                is_terminal: asking.is_terminal,
                from_stdin: asking.from_stdin,
            };
            return crate::cmd_key_remote::execute(ctx, &action, progress, store, credentials);
        }
        let result = match action {
            KeyAction::Rotate {
                alias,
                keep_old,
                key_type,
                key,
                ..
            } => run_job(
                ctx,
                Operation::Rotate,
                &alias,
                keep_old,
                key_type.as_deref(),
                key.as_deref(),
                progress,
                store,
                asking,
            )
            .map(|report| summary(ctx.json, Operation::Rotate, &report)),
            KeyAction::Install {
                alias,
                key_type,
                key,
                ..
            } => run_job(
                ctx,
                Operation::Install,
                &alias,
                false,
                key_type.as_deref(),
                key.as_deref(),
                progress,
                store,
                asking,
            )
            .map(|report| summary(ctx.json, Operation::Install, &report)),
            KeyAction::Status { group, .. } => status(ctx, &group),
            KeyAction::Folder {
                path,
                set,
                generate,
                clear,
                ..
            } => folder(ctx, &path, set, generate, clear),
            // **Unreachable**: the `Generate` arm above answers it before the
            // match. It is here so that the match is exhaustive, and it says
            // so rather than pretending to be a second implementation.
            KeyAction::Generate { .. } | KeyAction::Remote { .. } => Err(Fault::Usage(
                "✗ `key generate` and `key remote` are answered before the match\n".to_string(),
            )),
        };
        match result {
            Ok(stdout) => Output {
                stdout,
                stderr: String::new(),
                code: EXIT_OK,
            },
            Err(fault) => {
                let (code, message) = fault.into_parts();
                Output {
                    stdout: String::new(),
                    stderr: message,
                    code,
                }
            }
        }
    }

    /// Why the command did not do what it was asked.
    enum Fault {
        /// The person asked for something that is not there.
        NotFound(String),
        /// The command line or the files are wrong.
        Usage(String),
        /// The files could not be read or written.
        Config(String),
        /// The rotation or the install itself stopped.
        Rotation(RotationError),
    }

    impl Fault {
        /// The exit code and the message.
        ///
        /// The code comes from the **kind** of the failure and never from the
        /// English of the message: the server refusing the new key and the
        /// server not answering are different facts with different exits.
        fn into_parts(self) -> (u8, String) {
            match self {
                Fault::NotFound(m) => (EXIT_NOT_FOUND, m),
                Fault::Usage(m) => (EXIT_USAGE, m),
                Fault::Config(m) => (EXIT_CONFIG, m),
                Fault::Rotation(e) => {
                    let code = match e.kind {
                        RotationErrorKind::Authentication => EXIT_AUTH,
                        RotationErrorKind::Connect => EXIT_CONNECT,
                        RotationErrorKind::Refused => EXIT_USAGE,
                        _ => EXIT_GENERAL,
                    };
                    (
                        code,
                        format!(
                            "✗ stopped at step {} ({}): {}\n  \
                             the server: {}\n  the files: {}\n",
                            e.step.number(),
                            e.step.as_str(),
                            e.detail,
                            e.server_state.as_str(),
                            e.files_state.as_str()
                        ),
                    )
                }
            }
        }
    }

    /// The files and the settings the command needs.
    ///
    /// **One** value and not four parameters, because a caller that read the
    /// settings from one place and the paths from another could end up with a
    /// rotation that used one `settings.toml` and wrote another.
    pub(crate) struct Context {
        pub(crate) ssh_config: PathBuf,
        pub(crate) bookmarks: BookmarkStore,
        pub(crate) settings: emuterra_session::Settings,
    }

    /// Reads the files the command needs.
    /// [`context`] with the fault already turned into its message.
    pub(crate) fn context_or_message(ctx: &Ctx) -> Result<Context, String> {
        context(ctx).map_err(|fault| fault.into_parts().1)
    }

    fn context(ctx: &Ctx) -> Result<Context, Fault> {
        let ssh_config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())
            .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;
        let bookmarks_path = ctx.bookmarks_path.clone().ok_or_else(|| {
            Fault::Config(
                "✗ cannot determine the bookmarks path; pass --bookmarks with the path to \
                 bookmarks.toml\n"
                    .to_string(),
            )
        })?;
        let settings_path = ctx.settings_path.clone().ok_or_else(|| {
            Fault::Config(
                "✗ cannot determine the settings path; pass --config with the path to \
                 settings.toml\n"
                    .to_string(),
            )
        })?;
        // A `settings.toml` that cannot be read is **not** a fault here: the
        // schema's own defaults are the answer, and a rotation that refuses to
        // run because of a broken preferences file would be a worse outcome
        // than one that runs with the defaults. The settings come from **the
        // one loader**, so that a `--profile` reaches the rotation too.
        let settings = ctx
            .settings_lenient()
            .unwrap_or_else(|_| emuterra_session::Settings::default());
        Ok(Context {
            ssh_config,
            bookmarks: BookmarkStore::with_settings(bookmarks_path, settings_path),
            settings,
        })
    }

    /// Runs a rotation or an install, telling the sink about every step as it
    /// happens.
    #[allow(
        clippy::too_many_arguments,
        reason = "the command line's own options, each one a separate decision"
    )]
    fn run_job(
        ctx: &Ctx,
        operation: Operation,
        alias: &str,
        keep_old: bool,
        key_type: Option<&str>,
        key: Option<&str>,
        progress: &Progress,
        store: Arc<dyn SecretStore>,
        asking: Asking,
    ) -> Result<RotationReport, Fault> {
        let files = context(ctx)?;
        // The terminal's own resolution: a host a bookmark defines is dialled at
        // the bookmark's address, not looked up as a name.
        let resolved =
            emuterra_core::resolve_host(alias, &files.ssh_config, Some(&files.bookmarks.path));
        // **The alias has to be a host of the config, or of a bookmark.** The resolution of an
        // unknown alias answers with the alias itself as the hostname — the
        // same answer `ssh <alias>` gives — so "is this a host?" is asked of
        // the config's own list of hosts, and that list is the one the
        // sidebar and the manager show.
        if !is_a_host_of_the_config(alias, &files)
            && covering_bookmark(&files.bookmarks, alias).is_none()
        {
            return Err(Fault::NotFound(format!(
                "✗ no host named `{alias}` in the ssh config\n  \
                 list the hosts: emt hosts\n"
            )));
        }

        let kind = match key_type {
            None => default_key_type(&files.settings),
            Some(name) => KeyType::parse(name).ok_or_else(|| {
                Fault::Usage(format!(
                    "✗ `{name}` is not a kind of key\n  \
                     the kinds are: {}\n",
                    KeyType::ALL.join(", ")
                ))
            })?,
        };

        // The **bookmark** is where the new key is recorded, and it is also
        // where the old one is found: the bookmark's own `IdentityFile`
        // override is the file that is really in use.
        let bookmark = covering_bookmark(&files.bookmarks, alias).ok_or_else(|| {
            Fault::NotFound(format!(
                "✗ there is no bookmark for `{alias}`\n  \
                 the new key is recorded in the bookmark, and the bookmark \
                 is what the sidebar shows\n  \
                 import the host first: emt import {alias}\n"
            ))
        })?;
        let current = key_scope::current_identity(Some(&bookmark), &resolved);
        if operation == Operation::Rotate && current.is_none() {
            return Err(Fault::Usage(format!(
                "✗ `{alias}` has no private key to replace\n  \
                 a host that uses a password gets its first key with an install: \
                 emt key install {alias}\n"
            )));
        }

        // **Which key** — the one precedence rule, `key_scope::effective_key`.
        let explicit = key.and_then(KeyChoice::parse);
        let folder = key_scope::folder_of(&bookmark);
        let chosen = match folder.as_deref() {
            Some(path) => files
                .bookmarks
                .folder_key(path)
                .map_err(|e| Fault::Config(format!("✗ {e}\n")))?,
            None => None,
        };
        let target_key = effective_key(
            explicit.as_ref(),
            folder.as_deref(),
            chosen.as_ref(),
            KeyScope::from_settings(&files.settings),
        );

        let plan = RotationPlan {
            key_type: kind,
            passphrase: None,
            remove_old: !keep_old,
            key: target_key,
        };

        let store_known_hosts = files.settings.bool_or_default("ssh.store_known_hosts");
        // The vault has to be **unlocked** before it can answer anything, and
        // unlocking it means asking for the master password — from the
        // terminal, or from a pipe when the person said `--stdin`.
        //
        // Only an **install** needs the store: it is the one operation whose
        // step 2 authenticates with a **password**, and a rotation's two
        // connections use keys only. So a rotation of a host with a key never
        // asks for a master password it does not need.
        if operation == Operation::Install {
            store
                .prepare()
                .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;
        }
        let policy = emuterra_core::password::policy_from_settings(&files.settings);
        let cache_idle = files
            .settings
            .num_or_default("ssh.password_cache_idle_s")
            .max(0.0) as u64;
        let cache = Arc::new(SessionCache::new(std::time::Duration::from_secs(
            cache_idle,
        )));
        // **"Remember"** is the person's decision, and the flag is the way they
        // make it from the shell; without the flag the **policy** decides, and
        // it is the same policy the window's panel offers.
        let remember = asking.remember || policy.remembers_by_default();
        let asker = Arc::new(TerminalAsker::new(
            alias,
            asking.input,
            asking.is_terminal,
            asking.from_stdin,
            remember,
            Arc::clone(progress),
        ));
        let (source, outcome) = emuterra_core::password::KeyringPasswordSource::new(
            Arc::clone(&store),
            policy,
            cache,
            Arc::clone(&asker) as Arc<dyn PasswordAsker>,
            // The CLI's verifier is [`NoDecider`], which **refuses** every
            // unknown or changed key — so no key is ever confirmed here, and
            // the answer is `false`.
            Arc::new(|| false),
        );
        // A **closure** and not a function item: the context borrows it, and a
        // borrow of a temporary would not live long enough.
        let verifier = |resolved: &ResolvedHost| -> Arc<dyn HostKeyVerifier> {
            Arc::new(KnownHostsVerifier::new(
                resolved,
                store_known_hosts,
                Arc::new(NoDecider),
            ))
        };

        let target = emuterra_core::rotate::BookmarkTarget::new(
            files.bookmarks,
            &bookmark.name,
            &files.ssh_config,
        );
        let legacy_algorithms = emuterra_core::connect::LegacyRule::from_settings(
            &files.settings,
            ctx.bookmarks_path.clone(),
        )
        .allows(&bookmark.name);
        let context = RotationContext {
            legacy_algorithms,
            resolved: &resolved,
            passwords: Box::new(source),
            // The passphrase is read from the terminal, with the reader the
            // password uses.
            passphrases: Some(Box::new(
                emuterra_core::passphrase::KeyringPassphraseSource::new(
                    Arc::clone(&store),
                    policy,
                    Arc::new(crate::passphrase::TtyPassphrase::from_stdin_with(
                        asking.from_stdin,
                    )),
                ),
            )),
            verifier: &verifier,
            key_dir: key_scope::key_dir_of(&files.ssh_config),
            old_identity: current,
            target: Some(Box::new(target)),
        };

        let sink = Arc::clone(progress);
        // The **outcome** is what decides whether the password is written down,
        // and it is decided by **step 2**: the connection the server accepted
        // the password on. A password the server refused is thrown away, and a
        // password the server accepted is remembered — the store when the
        // policy and the person allow it, and the session cache always.
        let outcome_for_steps = outcome.clone();
        let observer = move |step: Step, result: StepResult| {
            if step == Step::Append {
                match &result {
                    StepResult::Done { .. } => {
                        let report = outcome_for_steps.connected();
                        crate::say_password_reports([report]);
                    }
                    _ => outcome_for_steps.failed(),
                }
            }
            let line = step_line(step, &result);
            if let Ok(mut sink) = sink.lock() {
                sink(line);
            }
        };
        let result = match operation {
            Operation::Rotate => rotate(alias, &plan, context, &observer),
            Operation::Install => install(alias, &plan, context, &observer),
        };
        // A run that stopped before the server accepted the password leaves
        // nothing behind: the answer is thrown away.
        if result.is_err() {
            outcome.failed();
        }
        result.map_err(|e| {
            // **The CLI could not ask.** The asker refused — there is no
            // terminal to ask on — and that is a different fact from "the
            // server refused the key": the message says what to do, and the
            // exit code says it is a **usage** fault (2) and not an
            // authentication failure (3).
            if let Some(refusal) = asker.refusal() {
                return Fault::Usage(refusal);
            }
            Fault::Rotation(e)
        })
    }

    /// The line one step makes.
    ///
    /// The **step's number** and its **name**, and then what it did — the same
    /// three facts the report carries, so a person watching the progress can
    /// compare it with the summary at the end.
    fn step_line(step: Step, result: &StepResult) -> String {
        let what = match result {
            StepResult::Done { detail } => detail.to_string(),
            StepResult::Skipped { reason } => format!("skipped: {reason}"),
            StepResult::Failed { detail } => format!("failed: {detail}"),
        };
        format!("  {}. {} — {what}", step.number(), step.as_str())
    }

    /// The summary, in the human form or as JSON.
    fn summary(json: bool, operation: Operation, report: &RotationReport) -> String {
        if json {
            // The JSON form carries the **steps** as well, because a script
            // that reads the result wants to know what happened and not only
            // where it ended.
            return serde_json::to_string_pretty(&json_of(operation, report)).unwrap_or_default()
                + "\n";
        }
        let mut out = String::new();
        match operation {
            Operation::Rotate => {
                out.push_str(&format!("✓ the key of {} was rotated\n", report.alias))
            }
            Operation::Install => out.push_str(&format!(
                "✓ a key was installed on {}; the password still works\n",
                report.alias
            )),
        }
        out.push_str(&format!(
            "  new key           {} ({})\n",
            report.new_identity.display(),
            report.key_origin.as_str()
        ));
        out.push_str(&format!(
            "  fingerprint       {}\n",
            report.fingerprint_sha256
        ));
        if let Some(retired) = &report.retired_identity {
            out.push_str(&format!("  retired key       {}\n", retired.display()));
        }
        if !report.old_key_still_used_by.is_empty() {
            out.push_str(&format!(
                "  old key kept      still used by {}\n",
                report.old_key_still_used_by.join(", ")
            ));
        }
        if let Some(hold) = &report.old_key_kept_for {
            out.push_str(&format!("  old key kept      {}\n", hold.describe()));
        }
        out.push_str(&format!(
            "  the server holds  {}\n",
            report.server_state.as_str()
        ));
        out
    }

    /// The JSON form of a finished run.
    fn json_of(operation: Operation, report: &RotationReport) -> serde_json::Value {
        let steps: Vec<serde_json::Value> = report
            .steps
            .iter()
            .map(|(step, result)| {
                let (outcome, detail) = match result {
                    StepResult::Done { detail } => ("done", detail.to_string()),
                    StepResult::Skipped { reason } => ("skipped", reason.to_string()),
                    StepResult::Failed { detail } => ("failed", detail.to_string()),
                };
                serde_json::json!({
                    "step": step.number(),
                    "name": step.as_str(),
                    "outcome": outcome,
                    "detail": detail,
                })
            })
            .collect();
        serde_json::json!({
            "operation": operation.as_str(),
            "alias": report.alias,
            "new_identity": report.new_identity.display().to_string(),
            "key_origin": report.key_origin.as_str(),
            "fingerprint_sha256": report.fingerprint_sha256,
            "retired_identity": report
                .retired_identity
                .as_ref()
                .map(|p| p.display().to_string()),
            "old_key_still_used_by": report.old_key_still_used_by,
            "old_key_kept_for": report.old_key_kept_for.as_ref().map(|h| h.as_str()),
            "server_state": report.server_state.as_str(),
            "files_state": report.files_state.as_str(),
            "steps": steps,
        })
    }

    /// `emt key status --group G` — the checklist's rows.
    fn status(ctx: &Ctx, group: &str) -> Result<String, Fault> {
        let files = context(ctx)?;
        let status = folder_status(
            group,
            &files.ssh_config,
            &files.bookmarks,
            KeyScope::from_settings(&files.settings),
            default_key_type(&files.settings),
        )
        .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;
        if status.members.is_empty() {
            return Err(Fault::NotFound(format!(
                "✗ no host is directly in the folder `{}`\n  \
                 a folder's hosts are the bookmarks whose group is its full path \
                 (`B/C` for the sub-folder C of B); list them: emt bookmark list\n",
                status.path
            )));
        }
        Ok(if ctx.json {
            serde_json::to_string_pretty(&status_json(&status)).unwrap_or_default() + "\n"
        } else {
            status_text(&status)
        })
    }

    /// The rows, as a person reads them — the same words the window's rows
    /// carry beside their colour.
    fn status_text(status: &FolderStatus) -> String {
        let mut out = format!("folder  {}\n", status.path);
        out.push_str(&format!("key     {}", status.target.describe()));
        match (&status.target, &status.key) {
            (KeyTarget::Own, _) => out.push_str(" — no shared key\n"),
            (_, Some(key)) => out.push_str(&format!(" — {}\n", key.display())),
            (_, None) => out.push_str(" — not generated yet\n"),
        }
        let width = status
            .members
            .iter()
            .map(|m| crate::table::width(&m.name))
            .max()
            .unwrap_or(0);
        for m in &status.members {
            out.push_str(&format!(
                "  {}  {:<8}  {:<7}  {}\n",
                crate::table::pad(&m.name, width),
                m.state.as_str(),
                m.operation.as_str(),
                m.identity.as_ref().map_or_else(
                    || "no key — password".to_string(),
                    |p| p.display().to_string()
                ),
            ));
        }
        let done = status
            .members
            .iter()
            .filter(|m| m.state == MemberState::Done)
            .count();
        out.push_str(&format!(
            "{done} of {} done; run each host on its own: emt key rotate <alias> / \
             emt key install <alias>\n",
            status.members.len()
        ));
        out
    }

    /// The JSON form of the rows.
    fn status_json(status: &FolderStatus) -> serde_json::Value {
        let target = match &status.target {
            KeyTarget::Own => "host",
            KeyTarget::Folder(_) => "folder",
            KeyTarget::File(_) => "file",
        };
        serde_json::json!({
            "folder": status.path,
            "target": target,
            "key": status.key.as_ref().map(|p| p.display().to_string()),
            "members": status.members.iter().map(|m| serde_json::json!({
                "name": m.name,
                "alias": m.alias,
                "state": m.state.as_str(),
                "operation": m.operation.as_str(),
                "identity": m.identity.as_ref().map(|p| p.display().to_string()),
            })).collect::<Vec<_>>(),
        })
    }

    /// `emt key folder <path> [--set F | --generate | --clear]`.
    fn folder(
        ctx: &Ctx,
        path: &str,
        set: Option<PathBuf>,
        generate: bool,
        clear: bool,
    ) -> Result<String, Fault> {
        let files = context(ctx)?;
        let path = emuterra_session::bookmarks::normalise_folder(path);
        if path.is_empty() {
            return Err(Fault::Usage(
                "✗ a folder path is needed — `B/C` for the sub-folder C of B\n".to_string(),
            ));
        }
        let change = if clear {
            Some(None)
        } else if generate {
            Some(Some(FolderKey::Generate))
        } else if let Some(file) = set {
            let written = file.display().to_string();
            if !emuterra_core::connect::expand_identity(&written).is_file() {
                return Err(Fault::NotFound(format!(
                    "✗ {written} does not exist\n  the folder's key has to be an existing \
                     private key file\n"
                )));
            }
            Some(Some(FolderKey::File(written)))
        } else {
            None
        };
        let changed = change.is_some();
        if let Some(choice) = change {
            files
                .bookmarks
                .set_folder_key(&path, choice)
                .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;
        }
        let choice = files
            .bookmarks
            .folder_key(&path)
            .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;
        let scope = KeyScope::from_settings(&files.settings);
        let target = effective_key(None, Some(&path), choice.as_ref(), scope);
        if ctx.json {
            let (kind, file) = match &choice {
                None => (serde_json::Value::Null, serde_json::Value::Null),
                Some(FolderKey::Generate) => ("generate".into(), serde_json::Value::Null),
                Some(FolderKey::File(f)) => ("file".into(), f.clone().into()),
            };
            return Ok(serde_json::to_string_pretty(&serde_json::json!({
                "folder": path,
                "choice": kind,
                "identity_file": file,
                "key_scope": scope.as_str(),
                "hosts_get": target.describe(),
            }))
            .unwrap_or_default()
                + "\n");
        }
        let said = match &choice {
            None => format!("no choice — ssh.key_scope = {} decides", scope.as_str()),
            Some(FolderKey::Generate) => "generate one for this folder".to_string(),
            Some(FolderKey::File(f)) => format!("the key file {f}"),
        };
        Ok(format!(
            "{}folder     {path}\nchoice     {said}\nhosts get  {}\n",
            if changed { "✓ " } else { "" },
            target.describe()
        ))
    }

    /// The kind of key the settings ask for (`ssh.keygen_type`).
    fn default_key_type(settings: &emuterra_session::Settings) -> KeyType {
        let name = settings
            .get_str("ssh.keygen_type")
            .map(str::to_string)
            .unwrap_or_else(|| {
                emuterra_session::defaults::default_str("ssh.keygen_type").to_string()
            });
        KeyType::parse(&name).unwrap_or_default()
    }

    /// The bookmark that covers the alias, if there is one.
    fn covering_bookmark(store: &BookmarkStore, alias: &str) -> Option<Bookmark> {
        let all = store.load().ok()?;
        let covering = emuterra_session::import::covering_bookmarks(&all, alias);
        covering.first().map(|b| (*b).clone())
    }

    /// Whether the alias is one of the config's **concrete** hosts.
    ///
    /// The same list the sidebar's import checklist and the manager show — one
    /// list, and not a second way of asking "is this a host?".
    pub(crate) fn is_a_host_of_the_config(alias: &str, files: &Context) -> bool {
        let candidates =
            emuterra_session::import::import_candidates(&files.ssh_config, &files.bookmarks.path);
        candidates.iter().any(|c| c.alias == alias)
    }

    /// The asker that reads a password from the **terminal**.
    ///
    /// ## What it is
    ///
    /// The question is the same one the window's panel asks — the host, the
    /// port, the user, the attempts left and the reason the last attempt failed
    /// — and the answer is the same: the password, and whether it may be
    /// remembered.
    ///
    /// ## The three rules it keeps
    ///
    /// * **A pipe is not a terminal.** A pipe is a script, and a script's
    ///   standard input is usually the output of something else. So the reading
    ///   is refused unless the person said `--stdin` — and the refusal names
    ///   the two things that *do* work: `emt password set` and `--stdin`.
    /// * **The password never reaches `argv`, the log or the output.** It is
    ///   read into a [`Secret`], and the prompt says the host and the attempts
    ///   and nothing else.
    /// * **A second question means the first password was refused**: the
    ///   question says so and says how many attempts are left.
    pub struct TerminalAsker {
        /// The host's alias — the message names it.
        alias: String,
        /// Where the bytes come from.
        input: Mutex<Box<dyn Read + Send>>,
        /// Whether that place is a terminal.
        is_terminal: bool,
        /// Whether the person said `--stdin`.
        from_stdin: bool,
        /// Whether the password may be remembered.
        remember: bool,
        /// Where the prompt goes — a **message**, and messages go to stderr.
        progress: Progress,
        /// The refusal, when there was one.
        refusal: Mutex<Option<String>>,
    }

    impl TerminalAsker {
        /// The asker, with everything it needs.
        pub fn new(
            alias: &str,
            input: Box<dyn Read + Send>,
            is_terminal: bool,
            from_stdin: bool,
            remember: bool,
            progress: Progress,
        ) -> Self {
            Self {
                alias: alias.to_string(),
                input: Mutex::new(input),
                is_terminal,
                from_stdin,
                remember,
                progress,
                refusal: Mutex::new(None),
            }
        }

        /// The refusal, if the asker refused.
        ///
        /// The reason it is **remembered** and not returned: the question is
        /// asked from the connect thread and the answer is a
        /// [`PasswordAnswer`], which has only two shapes — a password or a
        /// refusal. The sentence a person needs ("there is no terminal here;
        /// save the password first") does not fit in either, so it is kept
        /// beside the asker and read by the caller when the run fails.
        pub(crate) fn refusal(&self) -> Option<String> {
            self.refusal
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        /// Records the refusal and says why.
        fn refuse(&self, message: String) {
            let mut slot = self
                .refusal
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if slot.is_none() {
                *slot = Some(message);
            }
        }

        /// The prompt, as the person reads it.
        ///
        /// The **host and the attempts left** are in it, because a person who
        /// is asked for a password has to know which host is asking and how
        /// many tries are left — and the reason of the previous attempt is
        /// **first**, because a person who typed a wrong password has to be
        /// told why before they read anything else.
        fn prompt_text(&self, question: &PasswordQuestion) -> String {
            let mut text = String::new();
            if let Some(reason) = &question.last_error {
                text.push_str(&format!(
                    "  {reason} — {} attempt(s) left\n",
                    question.attempts_left
                ));
            }
            if question.host_key_just_accepted {
                text.push_str(
                    "  note: this host's key was confirmed in this session, so the password is \
                     kept for this session only and is not stored\n",
                );
            }
            text.push_str(&format!(
                "  the password for {}@{}:{}:\n",
                question.user, question.host, question.port
            ));
            text
        }
    }

    impl PasswordAsker for TerminalAsker {
        /// Asks for the password, and answers with it — or with a refusal.
        fn ask(&self, question: &PasswordQuestion) -> PasswordAnswer {
            // **A pipe is not a terminal.** The refusal is the sentence a
            // person needs, and it names the two things that do work.
            if !self.from_stdin && !self.is_terminal {
                self.refuse(format!(
                    "✗ `{}` needs a password and there is no terminal to ask on\n  \
                     the password is read from the terminal, and this is not one\n  \
                     save it first: emt password set {}\n  \
                     or read it from a pipe with --stdin\n",
                    self.alias, self.alias
                ));
                return PasswordAnswer::Cancelled;
            }
            // The prompt is a **message**: it goes to stderr with the rest of
            // the progress, and stdout stays the data.
            if let Ok(mut sink) = self.progress.lock() {
                sink(self.prompt_text(question));
            }
            let mut input = self
                .input
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // The **same reader** `emt password set` uses, so the master
            // password of the vault and the password of a host refuse the same
            // three things.
            let value = match crate::store::read_a_secret(
                &mut **input,
                self.from_stdin,
                self.is_terminal,
                "password",
            ) {
                Ok(value) => value,
                Err(message) => {
                    self.refuse(format!("✗ {message}\n"));
                    return PasswordAnswer::Cancelled;
                }
            };
            if value.is_empty() {
                self.refuse("✗ the password may not be empty\n".to_string());
                return PasswordAnswer::Cancelled;
            }
            PasswordAnswer::Given {
                password: Secret::new(value),
                remember: self.remember && question.remember_offered,
            }
        }
    }

    /// `emt key generate` — a key pair, written to disk.
    ///
    /// ## Why it is a module of its own
    ///
    /// Because it touches **no** credential store: it writes a key on this
    /// machine and asks for nothing but a passphrase. The other four commands
    /// go through the store's selection — which may unlock the vault and ask
    /// for its master password — and a command that unlocked the vault to make
    /// a key would ask for the master password of a file it never touches.
    ///
    /// ## The passphrase's three refusals
    ///
    /// The passphrase follows `emt password set`'s rules, because it is the
    /// same reader (`crate::store::read_a_secret`):
    ///
    /// * it is **never** taken from the command line — there is no argument
    ///   for it, and the parser has no way to accept one;
    /// * a **pipe** is read only with `--stdin`, because a pipe is a script and
    ///   a script's standard input is usually the output of something else;
    /// * an **empty** passphrase is refused — a private key on a disk without
    ///   one is a key that anybody who reads the disk has. `--no-passphrase`
    ///   says that out loud instead of leaving it to an empty line.
    ///
    /// On a **terminal** the passphrase is typed **twice** and the two must be
    /// the same — the dialog's rule, and the same reason: a mistyped
    /// passphrase on a key that cannot be opened again is a key nobody can use.
    pub mod generate {
        use super::*;
        use crate::EXIT_OK;
        use std::io::Read;

        /// Runs the command and prints what it produced.
        pub fn run(ctx: &Ctx, action: &KeyAction) -> u8 {
            output(ctx, action).print()
        }

        /// The command's output, computed and not printed.
        pub fn output(ctx: &Ctx, action: &KeyAction) -> Output {
            let asking = Asking::real(action);
            output_with_reading(ctx, action, asking.input, asking.is_terminal)
        }

        /// The command's output, with the **reader** and the answer to "is this
        /// a terminal" given.
        ///
        /// The seam a test uses: the passphrase comes from somewhere, and a
        /// test cannot arrange the real standard input.
        pub fn output_with_reading(
            ctx: &Ctx,
            action: &KeyAction,
            mut input: Box<dyn Read + Send>,
            is_terminal: bool,
        ) -> Output {
            match write(ctx, action, &mut input, is_terminal) {
                Ok(text) => Output {
                    stdout: text,
                    stderr: String::new(),
                    code: EXIT_OK,
                },
                Err(fault) => {
                    let (code, message) = fault.into_parts();
                    Output {
                        stdout: String::new(),
                        stderr: message,
                        code,
                    }
                }
            }
        }

        /// The command's own work.
        fn write(
            ctx: &Ctx,
            action: &KeyAction,
            input: &mut dyn Read,
            is_terminal: bool,
        ) -> Result<String, Fault> {
            let KeyAction::Generate {
                path,
                key_type,
                comment,
                no_passphrase,
                stdin,
            } = action
            else {
                return Err(Fault::Usage(
                    "✗ this is not a `key generate` command\n".to_string(),
                ));
            };

            // **The kind of key** is the schema's own default, and only the
            // schema's own names are accepted.
            let kind = key_type.clone().unwrap_or_else(|| {
                emuterra_session::defaults::default_str("ssh.keygen_type").to_string()
            });
            let allowed = emuterra_session::defaults::spec_for("ssh.keygen_type")
                .and_then(|s| s.allowed)
                .unwrap_or(&[]);
            if !allowed.contains(&kind.as_str()) {
                return Err(Fault::Usage(format!(
                    "✗ `{kind}` is not a kind of key this build has\n  it is one of {}\n",
                    allowed.join(", ")
                )));
            }
            let kind = emuterra_core::rotate::KeyType::parse(&kind).ok_or_else(|| {
                Fault::Usage(format!(
                    "✗ `{kind}` is not a kind of key this build has\n  it is one of {}\n",
                    allowed.join(", ")
                ))
            })?;

            // **The file** is `~/.ssh/id_<type>` unless the person names one.
            let path = match path {
                Some(p) => p.clone(),
                None => {
                    emuterra_core::keygen_file::default_path(kind.as_str()).ok_or_else(|| {
                        Fault::Usage(
                        "✗ the home directory is not known, so the file's name is not either\n  \
                         name the file: emt key generate <PATH>\n"
                            .to_string(),
                    )
                    })?
                }
            };

            // **The comment** is `user@host` of this machine unless the person
            // names one.
            let comment = comment
                .clone()
                .unwrap_or_else(emuterra_core::keygen_file::default_comment);

            // **The passphrase** — the three refusals, and the two readings.
            let passphrase = if *no_passphrase {
                None
            } else {
                Some(read_passphrase(input, *stdin, is_terminal)?)
            };

            let pair = emuterra_core::keygen_file::write_key_pair(
                &path,
                kind,
                &comment,
                passphrase.as_deref(),
            )
            .map_err(|e| Fault::Config(format!("✗ {e}\n")))?;

            Ok(summary(ctx.json, &pair))
        }

        /// Reads the passphrase, and refuses the three things.
        ///
        /// The **question** is said first at a terminal — `Passphrase: ` and
        /// `Passphrase again: ` — through the same reader the other secrets
        /// use, so the echo goes off and the question is on the screen at the
        /// same time.
        ///
        /// On a **terminal** it is typed twice and the two must be the same;
        /// on a **pipe** it is read once, and only with `--stdin`.
        fn read_passphrase(
            input: &mut dyn Read,
            from_stdin: bool,
            is_terminal: bool,
        ) -> Result<String, Fault> {
            if !from_stdin && !is_terminal {
                return Err(Fault::Usage(
                    "✗ the passphrase is read from the terminal, and this is not one\n  \
                     a passphrase on a pipe is in whatever produced the pipe; if that is \
                     what you want, say --stdin\n"
                        .to_string(),
                ));
            }
            // The echo is off while the passphrase is read — the **reader's**
            // guard: a passphrase is a secret, and a secret on the screen is a
            // secret in the scrollback of the terminal.
            //
            // The **question** is said first, the way `secret set`, the vault's
            // master password, `ai key set` and the export and import
            // passphrases say theirs: a read with the echo off and nothing on
            // the screen is a prompt-less cursor that stops answering until
            // Enter, and a person cannot tell it from a hung program.
            let first = crate::store::read_a_secret_typed(
                input,
                from_stdin,
                is_terminal,
                "passphrase",
                "Passphrase: ",
            );
            let first = first.map_err(|m| Fault::Usage(format!("✗ {m}\n")))?;
            if first.is_empty() {
                return Err(Fault::Usage(
                    "✗ the passphrase may not be empty\n  \
                     a private key without a passphrase is a key anybody who reads the disk \
                     has; say --no-passphrase if that is what you want\n"
                        .to_string(),
                ));
            }
            // A **pipe** carries one line: there is nobody there to type it
            // twice, and a second line would be the next thing in the pipe.
            if !is_terminal {
                return Ok(first);
            }
            // The second typing is read under the same guard as the first: the
            // reader turns the echo off on **each** read and puts the terminal
            // back when that read is over. Its question says that it is the
            // **second** one, so the person knows what is asked for.
            let again = crate::store::read_a_secret_typed(
                input,
                from_stdin,
                is_terminal,
                "passphrase",
                "Passphrase again: ",
            );
            let again = again.map_err(|m| Fault::Usage(format!("✗ {m}\n")))?;
            if again != first {
                // **Not** what they are: a refusal that quoted them would put
                // the secret in the terminal's scrollback.
                return Err(Fault::Usage(
                    "✗ the two passphrases do not match — the key was not written\n".to_string(),
                ));
            }
            Ok(first)
        }

        /// The result, as text or as JSON.
        fn summary(json: bool, pair: &emuterra_core::keygen_file::KeyPair) -> String {
            if json {
                let mut doc = serde_json::Map::new();
                doc.insert(
                    "private_key".to_string(),
                    serde_json::Value::String(pair.private_path.to_string_lossy().into_owned()),
                );
                doc.insert(
                    "public_key".to_string(),
                    serde_json::Value::String(pair.public_path.to_string_lossy().into_owned()),
                );
                doc.insert(
                    "fingerprint".to_string(),
                    serde_json::Value::String(pair.fingerprint_sha256.clone()),
                );
                doc.insert(
                    "comment".to_string(),
                    serde_json::Value::String(pair.comment.clone()),
                );
                let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(doc))
                    .unwrap_or_else(|_| "{}".to_string());
                text.push('\n');
                return text;
            }
            format!(
                "private key:  {}\npublic key:   {}\nfingerprint:  {}\n",
                pair.private_path.display(),
                pair.public_path.display(),
                pair.fingerprint_sha256
            )
        }
    }
}
