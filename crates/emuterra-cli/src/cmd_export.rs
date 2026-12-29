//! `emt export` — the sessions, the folder tree and — only when asked — the
//! passwords, written in one of seven formats.
//!
//! ## What it does
//!
//! ```text
//! emt export --format emuterra|json|csv|xlsx|mxtsessions|mremoteng|putty <path>
//!                 [--folder F] [--host NAME]… [--with-passwords [--plaintext]]
//!                 [--passphrase-stdin] [--mremoteng-password-stdin] [--force] [--json]
//! ```
//!
//! The **same** command the window's *Sessions → Export sessions…* runs: the
//! model is [`emuterra_session::exporters`] and the window and the command line differ only
//! in how they ask and in how they print.
//!
//! ## The five password rules, and where each one is
//!
//! 1. **Without passwords is the default** — `--with-passwords` is an explicit
//!    choice, and a format with no password field refuses it outright.
//! 2. **A plain-text export with passwords asks for a second confirmation**:
//!    the CLI needs `--with-passwords --plaintext` for the JSON, the CSV and
//!    the Excel sheet, and refuses `--with-passwords` alone with a message
//!    that suggests the `.emtexport`.
//! 3. **The file is written 0600** on Unix, through `emuterra-fsutil`'s atomic write
//!    — the same writer the settings and the bookmarks use.
//! 4. **The passwords are read at the moment of writing** and never reach a
//!    log, a `Debug` or the summary: the summary counts them and never prints
//!    one.
//! 5. **A host whose password is not in the store is exported without one**,
//!    and the summary says how many: "12 hosts, 9 with a password, 3 without".
//!
//! ## The passphrase
//!
//! The **native** format is always encrypted, so it always needs an export
//! passphrase. It is read from the **terminal** — a passphrase on the command
//! line is in the shell's history and in `ps` output — and `--passphrase-stdin`
//! is the only way a pipe is accepted, exactly as `password set` does it.
//!
//! ## The `trust` feature
//!
//! The export needs the credential store (for the passwords) and the sealing
//! (for the native format), so the command is behind the `trust` feature and
//! the **shipped** build has it — the same arrangement as `known-hosts`,
//! `password`, `vault` and `key`.

use crate::{Ctx, Output, EXIT_CONFIG};

/// What the command was asked to do.
#[derive(Debug, Clone)]
pub struct ExportArgs<'a> {
    /// The format's name — `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`,
    /// `mremoteng` or `putty`.
    pub format: &'a str,
    /// The file to write
    pub path: &'a std::path::Path,
    /// One folder — and everything below it.
    pub folder: Option<&'a str>,
    /// The named hosts.
    pub hosts: &'a [String],
    /// Include the passwords (off by default)
    pub with_passwords: bool,
    /// Confirm that a plain-text format may hold the passwords
    ///
    /// Anyone who opens a `json`, `csv` or `xlsx` file can read the passwords in it.
    pub plaintext: bool,
    /// Read the export passphrase from standard input
    pub passphrase_stdin: bool,
    /// Read mRemoteNG's master password from standard input
    ///
    /// Without it the file uses mRemoteNG's default master password, which does not protect the contents.
    pub mremoteng_password_stdin: bool,
    /// Replace a file that is already there
    pub force: bool,
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, args: &ExportArgs) -> u8 {
    output(ctx, args).print()
}

/// The command's output **without** printing it — the shape a test reads.
pub fn output(ctx: &Ctx, args: &ExportArgs) -> Output {
    #[cfg(feature = "trust")]
    {
        let unlocker = std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin());
        let selected = crate::store::selected(ctx, unlocker);
        output_with_selected(ctx, args, &selected)
    }
    #[cfg(not(feature = "trust"))]
    {
        let _ = (ctx, args);
        not_built()
    }
}

/// The message of a build that does not have the command.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "trust"))]
fn not_built() -> Output {
    Output::fault(
        "✗ this build of Emuterra has no `export` command\n  \
         this installation does not include it\n  \
         install the full release of emuterra\n",
        EXIT_CONFIG,
    )
}

#[cfg(feature = "trust")]
mod trust {
    use super::*;
    use crate::{EXIT_OK, EXIT_USAGE};
    use emuterra_session::exporters::{
        ExportFormat, ExportScope, ExportSet, PasswordCarriage, RenderOptions,
    };

    /// The command with the **store the caller chose** — the seam a test uses.
    ///
    /// The store of the product is built from the settings and the terminal,
    /// and a test can arrange neither: the test process's stdin is not a
    /// terminal, and a test that read the person's own store would be a test
    /// that changes the world.
    pub fn output_with_selected(
        ctx: &Ctx,
        args: &ExportArgs,
        selected: &crate::store::Selected,
    ) -> Output {
        output_with_store_reading(
            ctx,
            args,
            selected.store.as_ref(),
            &mut std::io::stdin(),
            crate::store::stdin_is_a_terminal(),
        )
    }

    /// The command with a store **and** the place the passphrase comes from.
    pub fn output_with_store_reading<R: std::io::Read>(
        ctx: &Ctx,
        args: &ExportArgs,
        store: &dyn emuterra_secrets::SecretStore,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        let Some(format) = ExportFormat::parse(args.format) else {
            return Output::fault(
                format!(
                    "✗ `{}` is not an export format — the ones that are: {}\n",
                    args.format,
                    ExportFormat::ALL
                        .iter()
                        .map(|f| f.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                EXIT_USAGE,
            );
        };

        // **Rule 2** — the second confirmation, before anything is read.
        if args.with_passwords && format.needs_plaintext_confirmation() && !args.plaintext {
            return Output::fault(
                format!(
                    "✗ the {} format writes the passwords in plain text — anyone who \
                     can read the file can read them\n  \
                     add --plaintext to say that is what you want, or use --format \
                     Emuterra for a file that is encrypted\n",
                    format.label()
                ),
                EXIT_USAGE,
            );
        }
        // **Rule 1** — a format with no password field refuses the request.
        if args.with_passwords && format.passwords() == PasswordCarriage::Never {
            return Output::fault(
                format!(
                    "✗ the {} format has no password field — export without passwords, \
                     or use --format emuterra\n",
                    format.label()
                ),
                EXIT_USAGE,
            );
        }

        // An existing file is not replaced unless the person says so.
        if !args.force && args.path.exists() {
            return Output::fault(
                format!(
                    "✗ {} is already there — use --force to replace it\n",
                    emuterra_session::display_path(args.path)
                ),
                EXIT_USAGE,
            );
        }

        let (store_path, ssh_config) = match paths(ctx) {
            Ok(v) => v,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let settings_path = ctx
            .settings_path
            .clone()
            .unwrap_or_else(|| store_path.clone());
        let bookmarks =
            emuterra_session::bookmarks::BookmarkStore::with_settings(store_path, settings_path);
        let scope = match (&args.folder, args.hosts.is_empty()) {
            (Some(f), _) => ExportScope::Folder(f.to_string()),
            (None, false) => ExportScope::Hosts(args.hosts.to_vec()),
            (None, true) => ExportScope::All,
        };
        let mut set = match emuterra_session::exporters::export_set(&bookmarks, &ssh_config, &scope)
        {
            Ok(v) => v,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };

        // The passwords, read **now** — at the moment of writing (rule 4).
        if args.with_passwords {
            if let Err(e) = store.prepare_existing() {
                return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
            }
            fill_passwords(&mut set, store);
        }

        // The passphrase, for the format that needs one.
        let passphrase = match format.passwords() {
            PasswordCarriage::Encrypted => {
                match read_passphrase(input, is_terminal, args.passphrase_stdin) {
                    Ok(p) => p,
                    Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
                }
            }
            _ => String::new(),
        };

        let bytes = match render(format, &set, args, &passphrase) {
            Ok(v) => v,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };

        if let Err(e) = emuterra_fsutil::write_atomic_detailed(args.path, &bytes) {
            return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
        }

        let summary = emuterra_session::exporters::summary(format, &set, args.with_passwords);
        if ctx.json {
            let value = serde_json::json!({
                "path": args.path.display().to_string(),
                "format": format.name(),
                "hosts": summary.hosts,
                "folders": summary.folders,
                "with_passwords": summary.with_passwords,
                "with_password": summary.with_password,
                "without_password": summary.without_password,
                // The **English** sentences: the JSON is a machine's answer,
                // and a machine reads English whatever the reader's language
                // is.
                "tree": summary.english_tree(),
                "notes": summary.english_notes(),
            });
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        let mut out = String::new();
        for line in summary.english_lines() {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str(&format!(
            "✓ written to {}\n",
            emuterra_session::display_path(args.path)
        ));
        Output::data(out, EXIT_OK)
    }

    /// Renders the set in the format, and seals it when the format needs it.
    fn render(
        format: ExportFormat,
        set: &ExportSet,
        args: &ExportArgs,
        passphrase: &str,
    ) -> Result<Vec<u8>, emuterra_session::exporters::ExportError> {
        use emuterra_session::exporters::ExportError;

        match format {
            ExportFormat::Emuterra => {
                // The payload is built in the session crate and **sealed**
                // here: the encryption is not in the crate the fast CLI reads
                // its settings with.
                let payload =
                    emuterra_session::exporters::native::payload(set, args.with_passwords)?;
                emuterra_core::export::seal(&payload, passphrase)
                    .map_err(|e| ExportError::Write(e.to_string()))
            }
            ExportFormat::Mremoteng => {
                let cipher = mremoteng_cipher(args)?;
                let encrypt = |value: &str| cipher.encrypt(value).map_err(|e| e.to_string());
                let options = RenderOptions {
                    with_passwords: args.with_passwords,
                    mremoteng_cipher: Some(&encrypt),
                    mremoteng_protected: !args.mremoteng_password_stdin,
                    mremoteng_kdf_iterations: iterations(),
                };
                emuterra_session::exporters::render(format, set, &options)
            }
            _ => emuterra_session::exporters::render(
                format,
                set,
                &RenderOptions {
                    with_passwords: args.with_passwords,
                    ..RenderOptions::default()
                },
            ),
        }
    }

    /// mRemoteNG's cipher — the default master password, or the one that was
    /// read.
    fn mremoteng_cipher(
        args: &ExportArgs,
    ) -> Result<emuterra_core::export::MremotengCipher, emuterra_session::exporters::ExportError>
    {
        use emuterra_session::exporters::ExportError;
        if !args.mremoteng_password_stdin {
            return Ok(emuterra_core::export::MremotengCipher::with_default_master(
                iterations(),
            ));
        }
        let mut input = std::io::stdin();
        let password =
            crate::store::read_a_secret(&mut input, true, false, "mRemoteNG master password")
                .map_err(ExportError::Write)?;
        if password.is_empty() {
            return Err(ExportError::Write(
                "the mRemoteNG master password may not be empty".to_string(),
            ));
        }
        Ok(emuterra_core::export::MremotengCipher::new(
            password,
            iterations(),
        ))
    }

    /// The PBKDF2 iteration count the mRemoteNG file declares.
    fn iterations() -> u32 {
        emuterra_session::defaults::default_i64("export.mremoteng_kdf_iterations") as u32
    }

    /// Fills the set's passwords from the store — **only** the hosts that have
    /// one.
    fn fill_passwords(set: &mut ExportSet, store: &dyn emuterra_secrets::SecretStore) {
        use emuterra_secrets::SecretKey;
        for host in &mut set.hosts {
            let key = SecretKey::ssh(&host.hostname, host.port, &host.user);
            host.password_key = Some(key.user.clone());
            if let Ok(Some(secret)) = store.get(&key) {
                host.password = Some(emuterra_session::exporters::ExportPassword::new(
                    secret.expose(),
                ));
            }
        }
    }

    /// Reads the export passphrase — from the terminal, or from a pipe the
    /// person said was a pipe.
    fn read_passphrase<R: std::io::Read>(
        input: &mut R,
        is_terminal: bool,
        from_stdin: bool,
    ) -> Result<String, String> {
        let passphrase = crate::store::read_a_secret_typed_flagged(
            input,
            from_stdin,
            is_terminal,
            "export passphrase",
            "--passphrase-stdin",
            "Export passphrase: ",
        )?;
        if passphrase.is_empty() {
            return Err("the export passphrase may not be empty".to_string());
        }
        // The **shortest** passphrase the schema allows
        // (`export.min_passphrase_len`): the file holds every password when it
        // is asked to, and the passphrase is the only thing between that file
        // and whoever has a copy of it.
        let shortest =
            emuterra_session::defaults::default_i64("export.min_passphrase_len") as usize;
        if passphrase.chars().count() < shortest {
            return Err(format!(
                "the export passphrase must be at least {shortest} characters long"
            ));
        }
        Ok(passphrase)
    }

    /// The two files the command needs: the bookmark store and the ssh config.
    fn paths(ctx: &Ctx) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
        let bookmarks = ctx.bookmarks_path.clone().ok_or_else(|| {
            "cannot determine the bookmarks path; pass --bookmarks with the path to \
             bookmarks.toml"
                .to_string()
        })?;
        let ssh_config = crate::resolve_ssh_config(ctx.ssh_config.as_deref())?;
        Ok((bookmarks, ssh_config))
    }
}

/// The command with the **store the caller chose** — the seam a test uses.
#[cfg(feature = "trust")]
pub use trust::output_with_selected;

/// The command with a store **and** the place the passphrase comes from.
#[cfg(feature = "trust")]
pub use trust::output_with_store_reading;
