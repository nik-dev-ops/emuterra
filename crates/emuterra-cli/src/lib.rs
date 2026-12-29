//! `emuterra` — the command line library.
//!
//! ## Why this is a library and not only a binary
//!
//! The binary is thin on purpose: it parses the arguments and calls
//! `emuterra-session` / `emuterra-sshconf` / `emuterra-core`, formats the
//! output and nothing else. That claim is an **executable gate**, not a note:
//! `crates/emuterra-cli/tests/budget.rs` derives the package set from
//! `cargo metadata` and fails if any workspace member pulls in a GUI library.
//!
//! The library exists for one reason: **a test has to be able to call a
//! command with a store it chose.** The `password` commands read the credential
//! store, and the only store a test may use is a `MemoryStore` — the real one is
//! a side effect on the user's machine, and a test that wrote a secret into it
//! would be a test that changes the world. A binary crate's modules cannot be
//! reached from `tests/`, so the commands live here and `main.rs` is the
//! program that calls them.
//!
//! ## The two shapes a command has
//!
//! * `run` — parses nothing, prints and returns the exit code. What the
//!   binary calls.
//! * `output` — computes the same thing **without printing**, and hands back
//!   the text and the code. What a test reads.
//!
//! The second one exists because "the output must not contain the secret" is a
//! claim about **bytes**, and a claim about bytes cannot be checked by a test
//! that cannot see the bytes: `println!` writes to the process's stdout, which
//! a Rust test cannot capture without a crate this repository does not have.
//! Computing the output first and printing it afterwards makes the bytes
//! available to the test and changes nothing about what the user sees.

/// `emt ai` — the AI's key, the AI's actions, its log and its profile
/// file.
///
/// The key is **never** in `ai.toml`: the file holds a reference to it, and
/// the key itself lives in the OS keyring — or in the encrypted vault file
/// where the machine has no keyring. The **actions** read their text from a
/// file or from standard input, because the CLI has no live session, and they
/// **print** the answer — nothing is executed.
///
/// The commands need the `ai` feature of this build; the default build does
/// not have them at all, and the parser calls `ai` unknown.
pub mod cmd_ai;
pub mod display_safe;

/// `emt mcp --stdio` — the MCP server over the process's own streams.
///
/// It wraps the **library** of `emuterra_ai::mcp`: JSON-RPC 2.0 over stdio,
/// the permission gate in front of every call, and the audit log. It opens
/// **no socket** — the network transport is not built in this version.
///
/// The command needs the `ai` feature of this build, like the AI's own.
#[cfg(feature = "ai")]
pub mod cmd_mcp;

/// **What this build is** — the version, the commit, the build date and the
/// SSH stack's version.
///
/// The three build values are **compiled in** by the crate's build script, and
/// the clock is never read: the date is `SOURCE_DATE_EPOCH` and nothing else,
/// so two builds of the same commit are the same binary.
pub mod build_info;
/// `emt askpass` — the `SSH_ASKPASS` program another `ssh` calls.
///
/// The question comes in `argv[1]` and the answer goes to **standard
/// output**: the running window is asked first, the controlling terminal
/// with the echo off second, and with neither the answer is "no answer".
/// The store is never a source — *Use saved* is a button on the window's
/// panel, and a button is a person's act.
///
/// Behind the `trust` feature: it needs the echo guard (`emuterra-ptyx`) and
/// the IPC client.
#[cfg(feature = "trust")]
pub mod cmd_askpass;
pub mod cmd_bookmark;
pub mod cmd_completions;
pub mod cmd_config;
pub mod cmd_connect;
/// `emt crash` — the crash files, seen from the shell.
///
/// The crash reporter writes a file when the program panics; these three
/// commands **look at** those files and print the **draft** that sends one.
/// **Nothing is sent** — there is no endpoint in this build.
///
/// The command exists in every build; one without the `trust` feature says
/// that this build has no crash reporter, because "unrecognized subcommand"
/// would send the reader looking for a typo.
pub mod cmd_crash;
pub mod cmd_docs;
/// `emt doctor` and `emt diagnostics bundle` — what this
/// installation is, and a file a person can attach to a support request.
///
/// **Not** behind the `trust` feature: the doctor reads paths and the
/// settings, and not the credential store, so the fast build can answer it
/// too.
pub mod cmd_doctor;
/// `emt edit` — the edit of a remote file.
///
/// A remote change is asked about, never overwritten silently.
///
/// Behind the `trust` feature, like every command that opens a connection.
#[cfg(feature = "trust")]
pub mod cmd_edit;
/// `emt exec` — run a command on a host.
///
/// The **non-interactive** half of an SSH client: the standard input goes to
/// the command, the command's output comes back on stdout and its error
/// output on stderr, and the **exit code is the remote's**.
///
/// Behind the `trust` feature, like every command that opens a connection.
#[cfg(feature = "trust")]
pub mod cmd_exec;
pub mod cmd_export;
pub mod cmd_folder;
/// `emt history` — the commands this program ran.
pub mod cmd_history;
pub mod cmd_hosts;
pub mod cmd_import;
/// `emt open`, `tabs`, `close`, `broadcast` and `daemon` — the
/// **command line's half** of the IPC.
///
/// The four commands speak the protocol of `emuterra-ipc` to a **running
/// window**: `open` asks for a tab, `tabs` asks for the list, `close` asks
/// for a tab to go and `broadcast` writes into the panes. `daemon` starts
/// the window when none runs.
///
/// They are in the **default** build: they touch no SSH and no credential
/// store, and the keyring is 96 packages on Linux.
pub mod cmd_ipc;
pub mod cmd_key;
#[cfg(feature = "trust")]
pub mod cmd_key_remote;
pub mod cmd_keybinds;
pub mod cmd_known_hosts;
/// `emt licenses` — **where the third-party notices are**.
///
/// The file is installed beside the program, and the command says where it is
/// and how many entries it holds.
///
/// **Not** behind the `trust` feature: the command reads a file and counts
/// its lines, and the fast build can answer it too.
pub mod cmd_licenses;
/// `emt macro` — the **scripted half** of the macro recorder.
///
/// The store is `emuterra_session::macros`'s, so the window's *Macros* tab
/// and the command line read and write **the same files**.
///
/// The command is behind the `trust` feature: `macro` opens connections or
/// reads the credential store — the `play` of a macro into a running window
/// is the case, and it is an **exemption** until the window serves the IPC.
#[cfg(feature = "trust")]
pub mod cmd_macro;
pub mod cmd_paste_check;
pub mod cmd_preset;
/// `emt run` — one command on many hosts.
#[cfg(feature = "trust")]
pub mod cmd_run;
/// `emt secret` — what is in the credential store.
///
/// **`secret`**. The old names — `password` and `pw` — stay as **visible
/// aliases**, so a script that says `emt password ls` keeps working.
///
/// The store holds **two kinds** of secret: the **password** of a host
/// (`v1/{user}@{host}:{port}`) and the **passphrase** of a private key
/// (`v1/passphrase:{fingerprint}`). `secret ls` lists both and says which is
/// which; the **keys** only, never a value.
///
/// `secret get` prints a value, and only with an explicit **`--reveal`**. The
/// value goes to **stdout** and nowhere else: not into a log, not into an
/// error, not into a `Debug` and not into a `--json` document.
pub mod cmd_secret;
/// `emt serial …` — the serial console from the shell.
///
/// `ls`, `open`, `send` and `recv` are in the **default** build: a serial port
/// touches no SSH and no credential store, so the fast scripting binary can
/// open a device without the SSH stack's 200-odd packages.
///
/// `open` attaches the person's terminal to the line through
/// `emuterra-ptyx`'s `RawMode` — the guard that restores the terminal on drop
/// and by a panic hook — and `~.` on a line of its own detaches, the `cu`
/// convention. `send` and `recv` are the scripted half: the file's bytes go
/// out as they are, and the bytes that come back stop at `--until TEXT` or at
/// `--timeout S`.
pub mod cmd_serial;
/// `emt sftp` — the REPL and the one-shot commands.
///
/// The browser's operations from the shell: `ls`, `cd`, `pwd`, `get`, `put`,
/// `mkdir`, `rm`, `mv`, `chmod`, `stat`, `ln`, `readlink` and `df`. The
/// transfers go through the **same** runner as `emt put` and
/// `emt get`, on the **same** connection.
///
/// Behind the `trust` feature, like every command that opens a connection.
#[cfg(feature = "trust")]
pub mod cmd_sftp;
/// `emt shell-integration` — status, print, install, uninstall.
pub mod cmd_shell_integration;
pub mod cmd_show;
/// `emt ssh` — the **interactive** half of an SSH client.
///
/// A session: the terminal's own input goes to the remote, the remote's
/// output comes back, and the terminal is in **raw mode** for the life of the
/// session — restored when the session ends and by the panic hook while it
/// lives.
///
/// Behind the `trust` feature, like every command that opens a connection.
#[cfg(feature = "trust")]
pub mod cmd_ssh;
/// The **forwards of a session** — the config's `LocalForward`,
/// `RemoteForward` and `DynamicForward` and the command line's `-L`, `-R`
/// and `-D`.
///
/// Behind the `trust` feature, like every command that opens a connection.
#[cfg(feature = "trust")]
pub mod forwards;
/// The **history** of the commands the command line ran.
pub mod history;
/// The **pager** — the long output that goes through one (`cli.pager`,
/// `cli.pager_threshold_lines`).
pub mod pager;
/// The **old** name of [`cmd_secret`].
///
/// The command was renamed to `secret` and the module with it; the old path
/// stays so that the callers and the tests that used it keep working.
pub use crate::cmd_secret as cmd_password;

/// The program's own paths — resolved **once** for the whole process.
///
/// ## Why the resolution is cached
///
/// Because resolving them is not free: the answer is the executable's
/// directory (a system call), the portable flag beside it (a file probe) and
/// the platform's own directories (the known-folder calls of `dirs`). On this
/// machine that is **over two milliseconds**, and the command line asked for
/// the paths **twice** before it had parsed its arguments — once for the
/// catalogue's language and once for the settings and the bookmarks — so a
/// command that answers in a few milliseconds spent more than that on asking
/// **where its files are**.
///
/// The answer does not change while the program runs: the executable does not
/// move, and the environment it was started with does not change under it. So
/// the first ask pays and every later one is a copy.
pub fn paths() -> &'static emuterra_session::Paths {
    static PATHS: std::sync::OnceLock<emuterra_session::Paths> = std::sync::OnceLock::new();
    PATHS.get_or_init(emuterra_session::Paths::resolve)
}
/// `emt transfer` — the queue, seen and changed from the shell.
///
/// The commands act on the **journal**: `ls` reads it, `pause` and `cancel`
/// mark it, and `resume` runs the marked tasks in this process. `emt
/// sync` and `emt diff` — the folder comparison and the sync.
///
/// The **one way** sync of a folder (`sync`) and the **comparison** of two
/// folders or two files (`diff`). The comparison is the transfer crate's, and
/// the plan is its plan: the window's folder diff and these commands answer
/// the same question.
///
/// Behind the `trust` feature, like every command that may open a
/// connection.
#[cfg(feature = "trust")]
pub mod cmd_sync;
pub mod cmd_syntax;
#[cfg(feature = "trust")]
pub mod cmd_transfer;
/// `emt tunnel` — the tunnels from the shell.
///
/// The command reads the **stored** tunnels — of `tunnels.toml` and of the
/// bookmarks — writes new ones, and runs one in the **foreground**.
///
/// Behind the `trust` feature: a tunnel opens a connection and reads the
/// credential store, so the fast scripting build must not carry it.
#[cfg(feature = "trust")]
pub mod cmd_tunnel;
/// `emt update check|install|rollback` — the updater, from the shell.
///
/// The **rules** are the update crate's and the **bytes** come through its
/// transport seam; this module is the wiring — the four settings, the check,
/// the staging and the rollback.
///
/// The command exists in every build; one without the `trust` feature says
/// that this build has no updater, because "unrecognized subcommand" would
/// send the reader looking for a typo.
pub mod cmd_update;

/// `emt launch` — starts the window, swaps a staged update in and rolls
/// back a build that never draws.
pub mod cmd_launch;
pub mod cmd_validate;
/// `emt vault` — the vault file, seen and changed from the shell.
///
/// The command exists in every build — like `password` and `known-hosts` — and
/// a build without the `trust` feature says so instead of pretending the
/// command does not exist.
pub mod cmd_vault;
/// The **host key**, asked on the terminal.
///
/// The CLI has no window to ask in, so the question goes to the **terminal**,
/// in OpenSSH's own words — and a place that is not a terminal cannot answer
/// it, so the host key is refused.
#[cfg(feature = "trust")]
pub mod host_key_tty;
/// The **command line's own sentences**.
///
/// The catalogue the window reads, read by the shell too: the help, the
/// faults and the notes come from `assets/i18n/<language>.ftl`, and the
/// language is the one `ui.language` names.
pub mod i18n;
/// The design's keyboard-interactive, asked on the terminal.
///
/// Behind the `trust` feature, like the other half of the credential story:
/// the asker is the core's `KbdIntAsker`, and the core is what the `trust`
/// feature brings.
#[cfg(feature = "trust")]
pub mod kbdint;
/// The design's passphrase, read from the terminal.
///
/// Behind the `trust` feature, like the keyboard-interactive asker above it:
/// the asker is the core's `PassphraseAsker`, and the core is what the `trust`
/// feature brings.
#[cfg(feature = "trust")]
pub mod passphrase;
/// The **progress line** of a transfer — the bytes, the rate and the time
/// left.
///
/// The human line the commands write to stderr: `name — done/total bytes`, and
/// — once the samples are honest enough to say them — the rate and the time
/// that is left. The rate is measured **here**, from the samples of the bytes
/// that arrived; the engine counts the bytes and nothing else.
///
/// The module is in the **default** build: it is arithmetic over the samples
/// and it depends on nothing but the standard library.
pub mod progress;
/// OpenSSH's flags, read the way OpenSSH reads them.
///
/// The command-line layer of the resolver: `-p`, `-l`, `-i`, `-F`, `-J` and
/// every `-o Key=Value` map onto it, `-L`/`-R`/`-D` are refused — the **flag**
/// is what is missing, the forwarding is built and runs as `emt tunnel` —
/// and `cli.ssh_compat = false` turns the short forms off.
#[cfg(feature = "trust")]
pub mod ssh_args;
/// The credential store and the way the vault's master password is asked
/// for. Behind the `trust` feature, like the commands that use it: the store
/// is the OS keyring, and on Linux that is the whole secret-service D-Bus
/// stack.
#[cfg(feature = "trust")]
pub mod store;
pub mod table;

use clap::{Args, Subcommand};
use emuterra_session::{ConfigError, Settings};
use std::path::PathBuf;

/// Exit codes. A stable interface for scripts.
///
/// `bookmark add/rm/ls` use the same four. A new code means a new boundary in
/// the contract, and a script that distinguishes five codes from six has to be
/// written differently for each command. `6`, `7`, `9` and `130` stay undefined until the command that
/// needs them appears.
///
/// `emt key rotate` is the command that **refuses** (a host key the server
/// does not know, a password the server will not accept) and the command whose
/// **connection** fails (a host that cannot be reached), and the two are
/// different facts with different exits. The rotation's failure is a **value** —
/// [`emuterra_core::rotate::RotationErrorKind`] — so the exit code is chosen
/// from the kind and never from the English of the message.
pub const EXIT_OK: u8 = 0;
/// A general error — the operation could not be completed and the reason is
/// not one of the more specific ones.
pub const EXIT_GENERAL: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
/// The server **refused** the credentials.
pub const EXIT_AUTH: u8 = 3;
/// The **connection** was not established — DNS, a timeout, a refused port.
pub const EXIT_CONNECT: u8 = 4;
pub const EXIT_NOT_FOUND: u8 = 5;
/// **A tunnel or a port conflict**.
///
/// It is the code of the **tunnels**: a port that is taken, and a tunnel
/// that cannot be raised because of one.
///
/// It is a code of its own and not `1`, because a script that distinguishes
/// "the port is taken" from "the command failed" has to be written
/// differently for each — and a tunnel is the one thing in this program that
/// is **about a port**.
pub const EXIT_TUNNEL: u8 = 7;
pub const EXIT_CONFIG: u8 = 8;
/// **No running instance**.
///
/// It is the code of the commands that ask a **window** to do something, and
/// there is **no** such command in this build yet — the window serves no IPC.
pub const EXIT_NO_INSTANCE: u8 = 9;
/// **Interrupted**.
///
/// It is the code the **shell** reports for a program that was stopped with
/// `SIGINT`, and the code `emt tunnel start` answers when it is
/// interrupted.
pub const EXIT_INTERRUPTED: u8 = 130;

/// **The endpoint did not answer** — the AI's own code.
///
/// It is a **new** code and not `4`, because the two are different facts: `4`
/// is about the **connection** (DNS, a timeout, a refused port — the endpoint
/// was never reached), and this one is about the **answer**: the endpoint was
/// reached and gave back nothing this program can use — a status that is not a
/// success, or a body that is not the shape the provider's own documentation
/// describes.
pub const EXIT_NO_ANSWER: u8 = 10;

/// What a command produced: the text for **stdout** (data), the text for
/// **stderr** (messages) and the exit code.
///
/// "Stdout is data, stderr is messages". The two are kept apart here so that a
/// test can assert on each of them separately — and the claim that `password
/// ls` never prints a value is a claim about **both**.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// What goes to stdout.
    pub stdout: String,
    /// What goes to stderr.
    pub stderr: String,
    /// The exit code.
    pub code: u8,
}

impl Output {
    /// An output that is only a message on stderr, with a code.
    pub fn fault(message: impl Into<String>, code: u8) -> Self {
        Self {
            stdout: String::new(),
            stderr: message.into(),
            code,
        }
    }

    /// An output that is only data on stdout, with a code.
    pub fn data(text: impl Into<String>, code: u8) -> Self {
        Self {
            stdout: text.into(),
            stderr: String::new(),
            code,
        }
    }

    /// Writes the two texts where they belong and returns the code.
    ///
    /// Under `--json` ([`set_json_errors`]) a **failure that has no data** (a
    /// non-zero code and an empty stdout) is the one JSON object of the
    /// contract on stdout — [`json_error`], written by `main` from the text
    /// this method wrote — and the plain text stays on stderr. A failure that carries data (`diff` exits 1 with its document)
    /// is printed as it is.
    pub fn print(&self) -> u8 {
        // `main` applies the `--json` contract to every command from the text
        // it wrote (`FdTee`, on Unix and on Windows): a failure with no data
        // becomes the one JSON object on stdout **after** this method has
        // written the plain text to stderr, which the contract keeps. There is
        // no second path here, so the platforms cannot differ (CODE-B-14).
        if !self.stdout.is_empty() {
            // The **pager** (`cli.pager`, `cli.pager_threshold_lines`): the
            // long output goes through one when the standard output is a
            // terminal, and straight out when it is a pipe.
            //
            // A write that fails is not a reason to print the text a second
            // time: the bytes that were written are gone and the ones that
            // were not could not be written either. Text from the other
            // side never reaches the terminal raw; `--json` documents carry
            // no raw control bytes.
            let _ = crate::pager::write(
                &crate::display_safe::display_safe(&self.stdout),
                &crate::pager::pager_config(),
            );
        }
        if !self.stderr.is_empty() {
            eprint!("{}", crate::display_safe::display_safe(&self.stderr));
        }
        self.code
    }
}

/// Whether a failure is written as JSON (`--json`). Set once, by `main`.
static JSON_ERRORS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns the `--json` failure contract on or off (see [`json_error`]).
pub fn set_json_errors(on: bool) {
    JSON_ERRORS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether failures are written as JSON.
pub fn json_errors() -> bool {
    JSON_ERRORS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The failure of the `--json` contract: **one object on stdout**,
/// `{"error":{"code":N,"message":"…"}}`, with the same exit code the plain
/// text failure has. The message is the plain text without its `✗ ` marker and
/// the trailing newline.
pub fn json_error(code: u8, message: &str) -> String {
    let text = message.trim();
    let text = text.strip_prefix("✗ ").unwrap_or(text);
    serde_json::json!({ "error": { "code": code, "message": text } }).to_string()
}

/// Shared state for all subcommands: where the files are, whether it is JSON.
pub struct Ctx {
    pub json: bool,
    pub ssh_config: Option<PathBuf>,
    pub settings_path: Option<PathBuf>,
    pub bookmarks_path: Option<PathBuf>,
    /// The vault file (`~/.config/emuterra/vault.dat` by default).
    ///
    /// A separate flag, like `--config` and `--bookmarks`: the vault is a
    /// **file of its own**, and a test must not touch the person's own.
    pub vault_path: Option<PathBuf>,
    /// The settings **profile** in force — the `[profiles.<name>]` table of
    /// `settings.toml`.
    ///
    /// The flag is `--profile` and the environment variable is
    /// `EMUTERRA_PROFILE`; the flag wins over the variable, because the person
    /// who typed it meant it more than the shell they are in.
    pub profile: Option<String>,
    /// `--quiet`: no **notes** on stderr. The **data** on stdout is unchanged,
    /// and a **fault** is still reported — a note is a note and not a fault.
    pub quiet: bool,
    /// `--verbose`: say which settings file and which profile are in use.
    pub verbose: bool,
    /// `--yes`: do not ask for a confirmation.
    pub yes: bool,
    /// `--timeout`: the timeout of a connect and of an IPC call, in
    /// milliseconds. `None` — the settings' own bound.
    pub timeout: Option<u64>,
    /// `--color`: when the output is coloured.
    pub color: ColorChoice,
}

impl Default for Ctx {
    /// The values a command gets when the person named nothing.
    ///
    /// Every field's default is the **absent** one: no JSON, no file of its
    /// own, no profile, no notes. A `Ctx` built by hand in a test and one built
    /// by the parser without a flag are then **the same thing**, which is the
    /// point — a test that leaves a field out is testing the default and not a
    /// value it forgot.
    fn default() -> Self {
        Self {
            json: false,
            ssh_config: None,
            settings_path: None,
            bookmarks_path: None,
            vault_path: None,
            profile: None,
            quiet: false,
            verbose: false,
            yes: false,
            timeout: None,
            color: ColorChoice::Auto,
        }
    }
}

/// The colour policy of `--color`.
///
/// The three words are the ones `NO_COLOR` and `FORCE_COLOR` speak, so the
/// environment and the flag say the same thing. The CLI's own output carries no
/// colour today — the flag is the **policy**, and the commands that colour
/// their output read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorChoice {
    /// Colour only when the output goes to a terminal.
    #[default]
    Auto,
    /// Always colour.
    Always,
    /// Never colour.
    Never,
}

impl std::fmt::Display for ColorChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let word = match self {
            ColorChoice::Auto => "auto",
            ColorChoice::Always => "always",
            ColorChoice::Never => "never",
        };
        f.write_str(word)
    }
}

/// What the **one** settings loader can refuse.
///
/// The two are different facts and they are **different words**: a file that
/// cannot be read is the person's settings being broken, and a profile that is
/// not there is the person's **argument** being wrong. Both are exit `8` — the
/// configuration is invalid — but only one of them can be fixed by editing the
/// file, and the message says which.
#[derive(Clone, Debug)]
pub enum SettingsError {
    /// The settings file exists and cannot be read.
    Unreadable(ConfigError),
    /// The profile the person named is not in the file.
    UnknownProfile {
        /// The name that was asked for.
        name: String,
        /// The profiles that **are** there — empty when the file has none.
        available: Vec<String>,
    },
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingsError::Unreadable(e) => write!(f, "{e}"),
            SettingsError::UnknownProfile { name, available } => {
                write!(f, "no such profile `{name}`")?;
                if available.is_empty() {
                    write!(
                        f,
                        "\n  there are no profiles yet; add one with `[profiles.{name}]`"
                    )
                } else {
                    write!(f, "\n  the profiles are: {}", available.join(", "))
                }
            }
        }
    }
}

impl SettingsError {
    /// The exit code of this fault: **8** — the configuration is invalid.
    pub fn exit_code(&self) -> u8 {
        EXIT_CONFIG
    }
}

/// Prints the fault of the settings loader and returns its exit code.
///
/// **One** place, so that every command answers the same fault the same way:
/// the message on stderr and the code `8`.
///
/// The fault is said in the **reader's language**: the settings' own fault
/// (`ConfigError`) names its catalogue row, and this place reads the row.
pub fn settings_fault(e: &SettingsError) -> u8 {
    eprintln!("✗ {}", settings_message(e));
    e.exit_code()
}

/// The fault of the settings loader, in the reader's language.
fn settings_message(e: &SettingsError) -> String {
    match e {
        SettingsError::Unreadable(inner) => {
            crate::i18n::fault_sentence(inner.sentence(), &inner.to_string())
        }
        SettingsError::UnknownProfile { name, available } => {
            let head = crate::i18n::t_with("cmd.settings.unknown-profile", &[("name", name)]);
            let hint = if available.is_empty() {
                crate::i18n::t_with("cmd.settings.no-profiles", &[("name", name)])
            } else {
                crate::i18n::t_with(
                    "cmd.settings.profiles-are",
                    &[("profiles", &available.join(", "))],
                )
            };
            format!("{head}\n  {hint}")
        }
    }
}

/// Says what happened to a password the person asked to remember.
///
/// ## One helper, and why the **report** is not the helper's own decision
///
/// The window draws the same facts on its status strip (`app/notes.rs`'s
/// `say_password_reports`), and this is the terminal's half of the same rule. What
/// happened is decided once, in `emuterra-core`'s
/// [`emuterra_core::password::PasswordOutcome::connected`], and returned as a
/// [`emuterra_core::password::PasswordSaveReport`]; the front ends only *say* it.
///
/// Standard error and not the command's own output: a `--json` run must stay
/// machine-readable, and the transfer's progress lines are its data. `worth_saying`
/// is the filter — the two reports it drops are "nothing was parked" and "the box
/// was left unticked", which are not news.
///
/// The **secret is never in a report**: the target, the store's name and the
/// store's reason are all this prints.
///
/// Behind the `trust` feature: the report's type is `emuterra-core`'s, and only
/// the `trust` build has the crate — every command that calls this opens a
/// connection and stands on the same edge (`cmd_exec`, `cmd_key`'s `trust`
/// module, `cmd_ssh`, `cmd_transfer`).
#[cfg(feature = "trust")]
pub fn say_password_reports<I: IntoIterator<Item = emuterra_core::password::PasswordSaveReport>>(
    reports: I,
) {
    for report in reports {
        if report.worth_saying() {
            eprintln!(
                "{}",
                crate::i18n::t_with("cmd.lib.note", &[("what", &report.to_string())])
            );
        }
    }
}

/// Says what the program did with the **X11 display** (`ssh.x11_forwarding`).
///
/// The setting is read by `emuterra-core` ([`emuterra_core::x11`]) and the
/// sentence is the core's own — this only **says** it, on standard error,
/// like every other note of this crate.
///
/// A setting that cannot be honoured is **said, not silent**:
/// a person who turned the X11 display on and got a session without it must
/// be told why, and "this build does not carry the X11 channel" is a fact
/// they can act on.
#[cfg(feature = "trust")]
pub fn say_x11_note(settings: &emuterra_session::Settings) {
    if let Some(note) = emuterra_core::x11::x11_note(settings) {
        eprintln!(
            "{}",
            crate::i18n::t_with("cmd.lib.note", &[("what", &note)])
        );
    }
}

impl Ctx {
    /// The settings of this run — **the one loader**.
    ///
    /// Every read of `settings.toml` in this crate goes through this function, and
    /// a source test (`tests/profile.rs::every_settings_read_in_the_cli_
    /// goes_through_one_loader`) fails when a new one appears somewhere else.
    ///
    /// The loader does three things, in this order:
    ///
    /// 1. it reads the file (a **missing** file is the default values and not a
    ///    fault; a file that exists and cannot be read **is** a fault);
    /// 2. it applies the profile the person named — [`Settings::activate_profile`]
    ///    — and a profile that is not there is a fault with the names of the
    ///    ones that are;
    /// 3. it hands the settings over.
    ///
    /// The profile is applied **after** the file and not before: the base
    /// values are the file's, and the profile is a layer on top of them.
    pub fn settings(&self) -> Result<Settings, SettingsError> {
        let mut settings = match &self.settings_path {
            Some(path) => Settings::load(path).map_err(SettingsError::Unreadable)?,
            None => Settings::default(),
        };
        self.activate_profile(&mut settings)?;
        // The keepalive of every connect this run makes comes from the same
        // loader the window uses (`ssh.keepalive_interval_secs`,
        // `ssh.keepalive_retries`), the way `ssh.connect_timeout_ms` does: a
        // front end that forgot would run with the schema default 30 s x 3.
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_keepalive_from_settings(&settings);
        // The **window** the channel asks for and the **number of tries** the
        // dial gets (`ssh.channel_window_size`, `ssh.connection_attempts`) —
        // the same arrangement as the keepalive above, and for the same
        // reason: a front end that forgot would run with the schema's own
        // defaults and the person would see no difference at all.
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_connect_tuning_from_settings(&settings);
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_connect_timeout(emuterra_core::connect::connect_timeout(
            &settings,
            self.timeout,
        ));
        // The **pager** (`cli.pager`, `cli.pager_threshold_lines`): the long
        // output goes through one, and the decision needs the settings the
        // loader has just read.
        crate::pager::set_from_settings(&settings);
        Ok(settings)
    }

    /// The same loader, but a settings file that **cannot be read** is the
    /// default values.
    ///
    /// For the commands that need one key out of the file and never look at
    /// the rest: a rotation that refuses to run because the preferences file is
    /// broken is a worse outcome than one that runs with the defaults.
    /// **The profile is still strict** — a profile that is not there is a fault
    /// in every command, because a command that silently ignored it would
    /// answer with values the person did not ask for.
    pub fn settings_lenient(&self) -> Result<Settings, SettingsError> {
        let mut settings = match &self.settings_path {
            Some(path) => Settings::load(path).unwrap_or_default(),
            None => Settings::default(),
        };
        self.activate_profile(&mut settings)?;
        // The keepalive of every connect this run makes comes from the same
        // loader the window uses (`ssh.keepalive_interval_secs`,
        // `ssh.keepalive_retries`), the way `ssh.connect_timeout_ms` does: a
        // front end that forgot would run with the schema default 30 s x 3.
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_keepalive_from_settings(&settings);
        // The window and the number of tries — see the note in [`Ctx::settings`].
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_connect_tuning_from_settings(&settings);
        #[cfg(feature = "trust")]
        emuterra_core::connect::set_connect_timeout(emuterra_core::connect::connect_timeout(
            &settings,
            self.timeout,
        ));
        // The pager — see the note in [`Ctx::settings`].
        crate::pager::set_from_settings(&settings);
        // The **history** (`cli.history_limit`): how many lines of it are
        // kept and read.
        crate::history::set_limit_from_settings(&settings);
        Ok(settings)
    }

    /// Applies the profile in force, and names the ones that are there when
    /// the name is wrong.
    fn activate_profile(&self, settings: &mut Settings) -> Result<(), SettingsError> {
        let Some(name) = self.profile.as_deref() else {
            return Ok(());
        };
        if settings.activate_profile(name).is_ok() {
            return Ok(());
        }
        Err(SettingsError::UnknownProfile {
            name: name.to_string(),
            available: settings
                .profile_names()
                .into_iter()
                .map(str::to_string)
                .collect(),
        })
    }

    /// The keys the profile in force sets — the ones whose value the profile
    /// decided, and not the file.
    ///
    /// Empty when there is no profile. The keys are the profile's **own**
    /// dotted keys, and a key the schema does not know is not among them (it
    /// was never applied, and it is not in the listing either). A key the
    /// schema knows but whose **value** it refused (out of range, wrong type)
    /// **is** among them: the profile named it, the profile's value was not
    /// applied, and the warning that says so is on stderr — the marking says
    /// where the profile *reached*, and the warning says what it did there.
    pub fn profile_keys(&self, settings: &Settings) -> Vec<String> {
        let Some(name) = self.profile.as_deref() else {
            return Vec::new();
        };
        settings
            .profile(name)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }
}

#[derive(Subcommand)]
pub enum ConfigAction {
    /// The value of one key
    Get { key: String },
    /// Set a value and save
    Set { key: String, value: String },
    /// All the keys with their current values
    List {
        /// The section to list: General, Appearance, Terminal, Mouse, Keyboard, Shell, SSH, Transfer, Tunnels, AI, Search or Advanced
        #[arg(long, value_name = "NAME")]
        section: Option<String>,
    },
    /// The whole schema with type, default value and range
    DumpSchema,
}

#[derive(Subcommand)]
pub enum BookmarkAction {
    /// Add a bookmark
    ///
    /// A name that already exists is refused (exit 8).
    Add {
        /// Bookmark name (this is `name` in `bookmarks.toml`, not an ssh alias)
        name: String,
        /// Host address — mandatory, a bookmark without a host has nothing to open
        #[arg(long, value_name = "HOST")]
        hostname: String,
        /// User to log in as
        #[arg(long, value_name = "USER")]
        user: Option<String>,
        /// SSH port (22 by default)
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
        /// Group in the browser tree
        #[arg(long, value_name = "NAME")]
        group: Option<String>,
        /// Alias from `~/.ssh/config` that this bookmark overrides
        #[arg(long, value_name = "ALIAS")]
        alias: Option<String>,
        /// Free text
        #[arg(long, value_name = "TEXT")]
        note: Option<String>,
        /// Tag; repeat for more (`--tag a --tag b`)
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// Policy for saving the password: the default comes from `ssh.password_policy` and `ssh.save_passwords`; this is a switch, not a password input
        #[arg(long, overrides_with = "no_password_save")]
        password_save: bool,
        /// Do not save the password for this bookmark (overrides `--password-save`)
        #[arg(long)]
        no_password_save: bool,
        /// The preset whose settings the new bookmark starts from
        ///
        /// It carries session settings only, not the host: authentication, password saving, legacy algorithms, key file and syntax. Without the flag the default preset set by `bookmark preset apply` is used.
        #[arg(long, value_name = "NAME")]
        preset: Option<String>,
        /// The private-key file this host signs in with (stored as written, so
        /// `~/…` stays; it is expanded where the connect happens).
        #[arg(long, value_name = "PATH")]
        identity_file: Option<String>,
        /// Offer the legacy (weak) algorithms for this host: SHA-1, `3des-cbc` and the `ssh-rsa` host key
        ///
        /// The settings `ssh.legacy_algorithms` and `ssh.allow_legacy_algorithms_per_host` still decide whether the host may use them.
        #[arg(long)]
        legacy_algorithms: bool,
        /// This host's own `StrictHostKeyChecking`: `yes`, `no`, `accept-new`, `ask`, or `inherit` to use the SSH config's
        #[arg(
            long,
            value_name = "yes|no|accept-new|ask|inherit",
            value_parser = crate::cmd_bookmark::parse_strict_flag
        )]
        strict_host_key_checking: Option<crate::cmd_bookmark::StrictChoice>,
        /// The macro this host runs when it connects
        ///
        /// The name must exist in `macro.directory`. The bookmark stores the macro encrypted, never in clear text.
        #[cfg(feature = "trust")]
        #[arg(long, value_name = "NAME", overrides_with = "no_startup_macro")]
        startup_macro: Option<String>,
        /// Do not run a macro when this host connects — it clears the sealed one the bookmark carries
        #[cfg(feature = "trust")]
        #[arg(long)]
        no_startup_macro: bool,
    },
    /// Remove a bookmark by name (exit 5 if it does not exist)
    Rm {
        /// Bookmark name
        name: String,
    },
    /// Manage one host's tags
    Tag {
        #[command(subcommand)]
        action: BookmarkTagAction,
    },
    /// Move a bookmark into a folder — or out of every folder
    ///
    /// An empty `--to` moves it to the top of the tree. `--before` and `--after` place it next to another bookmark, in that bookmark's folder.
    Mv {
        /// Bookmark name
        name: String,
        /// The folder to move it into (empty = no folder)
        #[arg(
            long,
            value_name = "NAME",
            conflicts_with_all = ["before", "after"],
            required_unless_present_any = ["before", "after"]
        )]
        to: Option<String>,
        /// Put it just before this bookmark, in its folder
        #[arg(long, value_name = "BOOKMARK", conflicts_with = "after")]
        before: Option<String>,
        /// Put it just after this bookmark, in its folder
        #[arg(long, value_name = "BOOKMARK")]
        after: Option<String>,
    },
    /// Rename a bookmark
    ///
    /// A name that is taken is refused.
    Rename {
        /// The bookmark's current name
        from: String,
        /// The bookmark's new name
        to: String,
    },
    /// Copy a bookmark under another name
    ///
    /// The copy keeps the host, folder, tags and note.
    Cp {
        /// The bookmark to copy
        name: String,
        /// The name of the copy
        to: String,
    },
    /// Change the fields of a bookmark — only the ones that are named
    ///
    /// Fields you do not name keep their value. An empty `--group` removes the bookmark from its folder; an unknown name exits with code 5.
    Edit {
        /// The bookmark's name
        name: String,
        /// The folder it is in (empty = no folder)
        #[arg(long, value_name = "NAME")]
        group: Option<String>,
        /// The SSH port
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
        /// The user to log in as
        #[arg(long, value_name = "USER")]
        user: Option<String>,
        /// The free text
        #[arg(long, value_name = "TEXT")]
        note: Option<String>,
        /// The host address
        #[arg(long, value_name = "HOST")]
        hostname: Option<String>,
        /// The private-key file this host signs in with (stored as written, so
        /// `~/…` stays; it is expanded where the connect happens).
        #[arg(long, value_name = "PATH", overrides_with = "no_identity_file")]
        identity_file: Option<String>,
        /// Do not use a bookmark key file — clears the stored one
        #[arg(long)]
        no_identity_file: bool,
        /// This host's own `StrictHostKeyChecking`: `yes`, `no`, `accept-new`, `ask`, or `inherit` to use the SSH config's
        #[arg(
            long,
            value_name = "yes|no|accept-new|ask|inherit",
            value_parser = crate::cmd_bookmark::parse_strict_flag
        )]
        strict_host_key_checking: Option<crate::cmd_bookmark::StrictChoice>,
        /// The macro this host runs when it connects
        ///
        /// The name must exist in `macro.directory`. The bookmark stores the macro encrypted, never in clear text.
        #[cfg(feature = "trust")]
        #[arg(long, value_name = "NAME", overrides_with = "no_startup_macro")]
        startup_macro: Option<String>,
        /// Do not run a macro when this host connects — it clears the sealed one the bookmark carries
        #[cfg(feature = "trust")]
        #[arg(long)]
        no_startup_macro: bool,
    },
    /// Restore `bookmarks.toml` from its newest backup that still parses
    ///
    /// The replaced file is kept as `<file>.broken-<time>`. `--from N` picks `bookmarks.toml.N`; a backup that does not parse is refused (exit 8).
    Restore {
        /// The backup slot to restore (`bookmarks.toml.N`); default: the newest one that parses
        #[arg(long = "from", value_name = "N")]
        from: Option<u32>,
    },
    /// List bookmarks (optionally by group)
    Ls {
        /// Only bookmarks from this group
        #[arg(long, value_name = "NAME")]
        group: Option<String>,
    },
    /// The session presets — save, apply, ls, rm
    ///
    /// A preset is a named set of session settings for new bookmarks. Presets are stored in `presets.toml`.
    #[command(subcommand)]
    Preset(PresetAction),
}

#[derive(Subcommand)]
pub enum BookmarkTagAction {
    /// Add one normalized tag to a bookmark
    Add { alias: String, tag: String },
    /// Remove one tag, or all tags when TAG is omitted
    Rm { alias: String, tag: Option<String> },
    /// List a bookmark's tags
    Ls { alias: String },
}

/// `emt folder …` — the folders of the bookmark tree.
///
/// A folder is a **path** (`B/C`), and the commands are the shell's half of
/// the window's tree menu: the same store, the same refusals and the same
/// answers.
#[derive(Subcommand)]
pub enum FolderAction {
    /// Create a folder — even one that holds no host yet
    Add {
        /// The folder's full path (`PROD/db`)
        path: String,
    },
    /// Remove a folder — and only an empty one
    ///
    /// A folder with hosts in it is refused.
    Rm {
        /// The folder's full path
        path: String,
    },
    /// Rename a folder — and the hosts in it
    Rename {
        /// The folder's current path
        from: String,
        /// The folder's new path
        to: String,
    },
    /// Move a folder into another folder — with its hosts and sub-folders
    ///
    /// An empty `--to` makes it top-level. A folder cannot be moved into itself or its own sub-folders.
    Mv {
        /// The folder's full path
        path: String,
        /// The folder to move it into (empty = the top of the tree)
        #[arg(
            long,
            value_name = "NAME",
            conflicts_with_all = ["before", "after"],
            required_unless_present_any = ["before", "after"]
        )]
        to: Option<String>,
        /// Put it just before this folder (a full path), beside it
        #[arg(long, value_name = "FOLDER", conflicts_with = "after")]
        before: Option<String>,
        /// Put it just after this folder (a full path), beside it
        #[arg(long, value_name = "FOLDER")]
        after: Option<String>,
    },
    /// List the folders
    Ls,
}

/// The **session presets**.
#[derive(Subcommand)]
pub enum PresetAction {
    /// Save a session's settings as a preset
    ///
    /// It captures the settings that host would use.
    Save {
        /// The name of the preset
        name: String,
        /// The host whose session settings are captured
        #[arg(long, value_name = "ALIAS")]
        from: String,
    },
    /// Use a preset for new sessions
    ///
    /// Only bookmarks added afterwards are affected.
    Apply {
        /// The name of the preset
        name: String,
    },
    /// List the presets, and which one new sessions get
    Ls,
    /// Remove a preset (exit 5 if there is no such preset)
    Rm {
        /// The name of the preset
        name: String,
    },
}

/// `emt known-hosts` — the trust store, seen and edited from the shell.
///
/// The same three things the window does with it: list what is recorded, remove
/// an entry, and add one after the person has compared the fingerprint.
#[derive(Subcommand)]
pub enum KnownHostsAction {
    /// List the recorded host keys
    ///
    /// Without a host, every entry is listed.
    Ls {
        /// Host (an alias from the ssh config, or a host name)
        alias: Option<String>,
        /// The file to read (the user's `known_hosts` by default)
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
    },
    /// Remove the entries of a host
    Rm {
        /// Host (an alias from the ssh config, or a host name)
        host: String,
        /// The port (22 by default)
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
        /// The file to remove from (the user's `known_hosts` by default)
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
    },
    /// Add the host key of a host, after comparing the fingerprint
    ///
    /// The connection stops after the key exchange, so no credential is sent. Nothing is written unless the offered fingerprint matches `--accept-fingerprint`.
    Add {
        /// Host (an alias from the ssh config, or a host name)
        alias: String,
        /// The fingerprint to accept, in the form `ssh-keygen -l` prints: `SHA256:…`
        #[arg(long, value_name = "SHA256:…")]
        accept_fingerprint: String,
        /// The file to write to (the user's `known_hosts` by default)
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Replace the entry the host already has with a key of the same type
        ///
        /// Without it, a host already recorded with a different key of the same type is refused.
        #[arg(long)]
        replace: bool,
    },
}

/// `emt secret` — what is in the credential store.
///
/// The **keys** are shown; the values never are — with one exception, the
/// owner's `secret get --reveal`, which puts a value on **stdout** and nowhere
/// else.
///
/// ## `secret set`
///
/// The password is read from the **terminal**, never from the command line:
/// a password on `argv` is in the shell's history and in `ps` output, and the
/// CLI already refuses to echo an unknown argument's value for exactly that
/// reason (`redaction_of_unknown_argument` in `main.rs`).
#[derive(Subcommand)]
pub enum SecretAction {
    /// List the stored secrets — the keys only, never the values
    Ls {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Remove one stored secret
    Rm {
        /// An alias from the ssh config, or the key itself (`v1/user@host:port`)
        target: String,
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Save the password of a host
    Set {
        /// An alias from the ssh config, or the key itself (`v1/user@host:port`)
        target: String,
        /// Read the password from standard input instead of the terminal
        #[arg(long)]
        stdin: bool,
    },
    /// Open the store and report which backend it is
    ///
    /// The store is the OS keyring or the encrypted vault file, chosen by `secrets.backend`. The unlock lasts only for this command.
    Unlock {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Print the value of a stored secret — only with `--reveal`
    ///
    /// The value goes to standard output only, so `--reveal` cannot be combined with `--json`. A program that asks for a password can use `emt askpass` instead.
    Get {
        /// An alias from the ssh config, or the key itself (`v1/user@host:port`)
        target: String,
        /// Print the value
        ///
        /// Without it the command is refused (exit 2).
        #[arg(long)]
        reveal: bool,
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
}

/// The **old** name of [`SecretAction`].
///
/// The command was renamed from `password` to `secret` and the action with
/// it; the old name stays so that the callers that used it keep working.
pub type PasswordAction = SecretAction;

/// `emt ai` — the AI's own commands.
///
/// The key of an AI profile lives in the **credential store**, never in
/// `ai.toml`: the file holds a **reference** to it, and the reference is
/// `<service>.<user>` — `emuterra.ai.<profile>.<field>` for the AI's own
/// namespace.
///
/// The command needs the `ai` feature of this build; the shipped binary has
/// it.
#[derive(Subcommand)]
pub enum AiAction {
    /// The AI's key in the credential store — set, ls, rm
    ///
    /// Keys are read from the terminal; `--stdin` allows a pipe.
    #[command(subcommand)]
    Key(AiKeyAction),
    /// Say what the MCP command rules make of a command, an SQL text or a script
    ///
    /// Prints `safe`, `destructive`, `deny` or `unknown` and the rule from `ai.mcp.rules.*`. `--sql` or `--script` sets how the text is read, `@FILE` reads it from a file. Nothing is run.
    #[command(name = "check-command")]
    CheckCommand {
        /// Read the text as SQL
        #[arg(long, conflicts_with = "script")]
        sql: bool,
        /// Read the text as the content of a script with this extension
        #[arg(long, value_name = "EXT")]
        script: Option<String>,
        /// The text, or `@FILE` to read it from a file
        #[arg(value_name = "TEXT")]
        text: String,
    },
    /// Check the AI's own setup — the profile, the model, the key and the endpoint
    ///
    /// Reports whether the key is present and the endpoint answers; the key is never printed.
    Test {
        /// The profile of `ai.toml` to check — `default`
        #[arg(long = "ai-profile", value_name = "NAME")]
        ai_profile: Option<String>,
    },
    /// List the models the endpoint lists
    ///
    /// Uses the OpenAI-compatible model list, so local servers work too.
    Models {
        /// The profile of `ai.toml` to list the models of — `default`
        #[arg(long = "ai-profile", value_name = "NAME")]
        ai_profile: Option<String>,
    },
    /// Explain the text of a file or of standard input
    ///
    /// Text comes from a file (`--file` or the argument) or standard input (`-`).
    Explain(AiInput),
    /// Suggest a fix for the error in a file or in standard input
    ///
    /// The suggested command is printed for review.
    Fix(AiInput),
    /// Turn a request in plain language into a command and print it
    ///
    /// A command that changes the system comes with a warning on standard error.
    Command {
        /// The request, in plain language — `-` reads it from standard input
        #[arg(value_name = "REQUEST")]
        request: Option<String>,
        /// Read the request from this file instead of from the argument
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// The profile of `ai.toml` to use — the settings' `ai.profile` by default
        #[arg(long = "ai-profile", value_name = "NAME")]
        ai_profile: Option<String>,
    },
    /// Translate the text of a file or of standard input
    Translate(AiInput),
    /// Summarise the text of a file or of standard input
    Summarise(AiInput),
    /// Ask the model about an image file
    ///
    /// PNG, JPEG, GIF and WebP up to `ai.image_max_bytes` are accepted.
    Vision {
        /// The image file to send
        #[arg(long, value_name = "PATH")]
        image: PathBuf,
        /// The question about the picture (a description by default)
        #[arg(value_name = "PROMPT")]
        prompt: Option<String>,
        /// The profile of `ai.toml` to use — the settings' `ai.profile` by default
        #[arg(long = "ai-profile", value_name = "NAME")]
        ai_profile: Option<String>,
    },
    /// The decisions in the audit log — and never the content
    ///
    /// The log is `ai.audit_path`, by default `<config>/logs/ai-audit.jsonl`. Text sent to a model is never recorded.
    Audit,
    /// Write the default `ai.toml` — and never over a file that is there
    ///
    /// An existing file is not overwritten (exit 8).
    Init {
        /// Write the profile file here instead of `<config>/ai.toml`
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
    },
}

/// Where one `emt ai` action reads its text — from a **file** or from
/// **standard input**.
///
/// A **path** may be given positionally (`emt ai explain out.txt`) or
/// with `--file`; `-` and no argument both mean standard input. The two forms
/// are one source and giving both at once is a usage fault.
#[derive(Args, Debug, Clone, Default)]
pub struct AiInput {
    /// The file to read, or `-` for standard input (standard input by
    /// default)
    #[arg(value_name = "PATH")]
    pub path: Option<String>,
    /// The file to read — the same as giving the path as the argument
    #[arg(long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// The profile of `ai.toml` to use — the settings' `ai.profile` by default
    #[arg(long = "ai-profile", value_name = "NAME")]
    pub ai_profile: Option<String>,
}

/// `emt ai key` — the AI's key in the credential store.
///
/// Every action carries `--stdin`, because every action can be the one that
/// unlocks the vault: the OS keyring has no master password, but the vault
/// file does, and it is asked for on the terminal.
#[derive(Subcommand)]
pub enum AiKeyAction {
    /// Save the key of one field of one profile
    ///
    /// It prints the reference that the profile's `api_key_ref` uses.
    Set {
        /// The profile the key belongs to — `default`
        #[arg(value_name = "PROFILE")]
        profile_name: String,
        /// The field the key belongs to — `anthropic`
        #[arg(value_name = "FIELD")]
        field: String,
        /// Read the key from standard input instead of the terminal
        #[arg(long)]
        stdin: bool,
    },
    /// List the AI's keys — the references only, never the values
    Ls {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Remove one key of the AI
    Rm {
        /// The profile the key belongs to — `default`
        #[arg(value_name = "PROFILE")]
        profile_name: String,
        /// The field the key belongs to — `anthropic`
        #[arg(value_name = "FIELD")]
        field: String,
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
}

/// `emt vault` — the **vault file**, seen and changed from the shell.
///
/// The vault is the store for the machines that have no OS keyring: a headless
/// Linux, a container, a session without a Secret Service. It is encrypted with
/// a **master password**, which is asked for **on the terminal** and never on
/// the command line.
#[derive(Subcommand)]
pub enum VaultAction {
    /// Create the vault
    ///
    /// The master password is asked twice. An existing vault is not replaced.
    Init {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Show the vault: where it is, whether it exists, and how many entries it holds
    ///
    /// It asks for the master password to count the entries; values are never shown.
    Status {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Change the master password
    ///
    /// Every entry is re-encrypted and the file is replaced; no backup copy is kept.
    Passwd {
        /// Read the master passwords from standard input instead of the terminal
        #[arg(long)]
        stdin: bool,
    },
    /// Remember the master password on this computer
    ///
    /// The password is sealed for your user account on this computer and commands then run without asking. Any program running as you can unseal it.
    Remember {
        /// Read the master password from standard input instead of the terminal
        ///
        /// Only the encrypted vault needs a master password.
        #[arg(long)]
        stdin: bool,
    },
    /// Forget the remembered master password
    ///
    /// The vault itself is not changed.
    Forget,
}

/// `emt syntax` — the **user's own** syntax definitions.
///
/// Three commands over the eight `custom-…` slots, each one a `.msyn` file in
/// a `syntax/` directory beside `settings.toml`.
///
/// The names are the **command names**, not English verbs: `ls`, not `list`.
#[derive(Subcommand)]
pub enum SyntaxAction {
    /// List the definitions — the built-in ones and the eight user slots
    Ls,
    /// Import a `.msyn` file into a user slot
    ///
    /// A file that does not parse is refused and nothing is written.
    Import {
        /// The `.msyn` file to import
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// The slot to import into (the first empty one by default)
        #[arg(long, value_name = "NAME")]
        slot: Option<String>,
    },
    /// Export a definition to a `.msyn` file
    Export {
        /// The definition to export — a built-in preset or `custom-1`…`custom-8`
        #[arg(value_name = "NAME")]
        name: String,
        /// The file to write
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
}

/// `emt shell-integration` — the **shell integration**, from the shell.
///
/// Four commands:
///
/// * `status` — per shell: whether the local shell is started with the
///   scripts, whether the rc file carries the block, and where the backups
///   are;
/// * `print <shell>` — the snippet a person puts on a **remote** host (the
///   program never writes to one);
/// * `install <shell>` and `uninstall <shell>` — the **explicit** way to
///   edit a local rc file. The diff is printed either way and **nothing is
///   written without `--yes`**, and the backup is written **before** the rc
///   file.
#[derive(Subcommand)]
pub enum ShellIntegrationAction {
    /// What is installed, per shell
    Status,
    /// The snippet for a remote host
    Print {
        /// The shell: `bash`, `zsh` or `fish`
        #[arg(value_name = "SHELL")]
        shell: String,
    },
    /// Install the block into a local rc file
    Install {
        /// The shell: `bash`, `zsh` or `fish`
        #[arg(value_name = "SHELL")]
        shell: String,
    },
    /// Remove the block from a local rc file
    Uninstall {
        /// The shell: `bash`, `zsh` or `fish`
        #[arg(value_name = "SHELL")]
        shell: String,
    },
}

/// `emt keybinds` — the **table** of rebindable actions.
///
/// The table is `emuterra_session::keybinds::KEYBINDINGS`: one table, in the
/// crate that owns the settings, so the window and this command cannot
/// disagree about what is rebindable.
///
/// `export` and `import` come with the Keybindings panel; `list` is the half
/// that needs nothing but the table.
#[derive(Subcommand)]
pub enum KeybindsAction {
    /// List every rebindable action, with the sequence in force
    ///
    /// Shows the action, settings key, current and default sequence, context and source.
    #[command(visible_alias = "ls")]
    List,
    /// Write the binding keys to a file, in `settings.toml`'s shape
    ///
    /// Without a file it writes to standard output.
    Export {
        /// The file to write; stdout when it is not named
        #[arg(value_name = "FILE")]
        out: Option<std::path::PathBuf>,
    },
    /// Read the binding keys from a file, into the settings
    ///
    /// Every entry is checked first; one bad entry means nothing is written.
    Import {
        /// The file to read
        #[arg(value_name = "FILE")]
        file: std::path::PathBuf,
    },
}

/// `emt transfer` — the **queue**.
///
/// The five commands act on the journal: `ls` reads it, `pause` and
/// `cancel` mark the tasks in it, `resume` runs them here, and `sweep`
/// removes the part files the transfers that will not be resumed left
/// behind.
#[derive(Subcommand)]
pub enum TransferAction {
    /// List the transfers the journal knows about
    ///
    /// The id is the file path; `pause`, `cancel` and `resume` take it.
    Ls,
    /// Pause a transfer
    ///
    /// A paused transfer is not restarted after a restart.
    Pause {
        /// The task — the path of the file
        #[arg(value_name = "ID")]
        id: Option<String>,
        /// Every task in the journal
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
    /// Run the paused transfers here
    ///
    /// Finished parts are kept. A source that changed since is not resumed.
    Resume {
        /// The task — the path of the file
        #[arg(value_name = "ID")]
        id: Option<String>,
        /// Every task that can be resumed
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
    /// Cancel a transfer
    ///
    /// The partial file is deleted and the destination is left as it was.
    Cancel {
        /// The task — the path of the file
        #[arg(value_name = "ID")]
        id: Option<String>,
        /// Every task in the journal
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
    /// Remove a finished transfer from the journal
    ///
    /// Only done, failed or cancelled transfers; cancel an active one first.
    Rm {
        /// The task — the path of the file
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Remove every done and cancelled transfer from the journal
    ///
    /// Failed transfers stay.
    Clear,
    /// Remove the part files the transfers left behind
    ///
    /// Removes `.emuterra-part-*` files of finished, failed or cancelled transfers in the journal.
    Sweep,
}

/// `emt key` — the **private key** of a host.
///
/// `rotate` and `install` are the shell's half of the window's *Rotate key…*
/// and *Install key…* buttons: the **same** five steps, the **same**
/// refusals, and the **same** rule that no step can lock the person out.
/// `status` and `folder` are the folder checklist's and the *Folder key…*
/// panel's halves.
#[derive(Subcommand)]
pub enum KeyAction {
    /// Rotate the private key of a host
    ///
    /// Generates a key, adds it on the server, verifies it on a second connection, removes the old line and switches the host to the new key.
    Rotate {
        /// The host — an alias from the ssh config
        alias: String,
        /// Keep the old key on the server
        ///
        /// Use it for a key that is shared with something else.
        #[arg(long)]
        keep_old: bool,
        /// The kind of key to generate (`ssh.keygen_type` by default)
        #[arg(long = "type", value_name = "TYPE")]
        key_type: Option<String>,
        /// Which key the host moves to: `group`, `host`, or a key file
        ///
        /// `group` uses the folder's key, `host` creates a key for this host only, a path uses that private key. Without it the folder's choice, then `ssh.key_scope`, decide.
        #[arg(long = "key", value_name = "KEY")]
        key: Option<String>,
        /// Remember the password the host asks for
        ///
        /// Without it `ssh.password_policy` and `ssh.save_passwords` decide.
        #[arg(long)]
        remember: bool,
        /// Read the secrets from standard input instead of the terminal
        ///
        /// For the vault's master password and the host's password.
        #[arg(long)]
        stdin: bool,
    },
    /// Install a key on a host that uses a password
    ///
    /// The key is added to the server's `authorized_keys`, verified on a second connection and recorded in the bookmark; the password stays valid. A host that already has a key is refused; use `key rotate`.
    Install {
        /// The host — an alias from the ssh config
        alias: String,
        /// The kind of key to generate (`ssh.keygen_type` by default)
        #[arg(long = "type", value_name = "TYPE")]
        key_type: Option<String>,
        /// Which key: `group`, `host`, or a key file — as for `rotate`
        #[arg(long = "key", value_name = "KEY")]
        key: Option<String>,
        /// Remember the password the host asks for
        ///
        /// Without it `ssh.password_policy` and `ssh.save_passwords` decide.
        #[arg(long)]
        remember: bool,
        /// Read the secrets from standard input instead of the terminal
        ///
        /// For the vault's master password and the host's password.
        #[arg(long)]
        stdin: bool,
    },
    /// Show whether each host in a sidebar folder uses the folder's key
    ///
    /// Only hosts directly in the folder are listed. Change one with `key install` or `key rotate`.
    Status {
        /// The folder's full path — `B/C` for the sub-folder `C` of `B`
        #[arg(long = "group", value_name = "PATH")]
        group: String,
        /// Read the master password of the vault from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// Show or set the key of a sidebar folder
    ///
    /// Without an option the current choice is shown.
    Folder {
        /// The folder's full path — `B/C` for the sub-folder `C` of `B`
        path: String,
        /// Use this existing private key file for the folder's hosts
        #[arg(long, value_name = "FILE", conflicts_with_all = ["generate", "clear"])]
        set: Option<PathBuf>,
        /// Generate one key for this folder
        #[arg(long, conflicts_with = "clear")]
        generate: bool,
        /// Forget the folder's choice
        #[arg(long)]
        clear: bool,
        /// Read the master password of the vault from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// Generate a key pair
    ///
    /// The private key gets mode `0600`, the `.pub` is written beside it, and an existing file is not overwritten. The passphrase is typed twice on the terminal.
    Generate {
        /// Where the private key is written
        ///
        /// `~/.ssh/id_<type>` if not given.
        #[arg(value_name = "PATH")]
        path: Option<PathBuf>,
        /// The kind of key (`ssh.keygen_type` by default)
        #[arg(long = "type", value_name = "TYPE")]
        key_type: Option<String>,
        /// The comment written into the public key
        ///
        /// `user@host` of this computer if not given.
        #[arg(long, value_name = "COMMENT")]
        comment: Option<String>,
        /// Write the key without a passphrase
        ///
        /// Anyone who can read the file can then use the key.
        #[arg(long, conflicts_with = "stdin")]
        no_passphrase: bool,
        /// Read the passphrase from standard input instead of the terminal
        #[arg(long)]
        stdin: bool,
    },
    /// The keys a server accepts: list, add, remove
    ///
    /// Edits the account's `authorized_keys`: only the lines you pick change, the file is backed up and replaced atomically, and changes that could lock you out are refused.
    Remote {
        #[command(subcommand)]
        action: RemoteKeyAction,
    },
}

/// `emt key remote` — the keys a server account accepts.
#[derive(Subcommand)]
pub enum RemoteKeyAction {
    /// List the keys a host accepts
    ///
    /// As root, `--user` names another account and `--all-users` lists all. `--group` lists the hosts of a folder.
    List {
        /// The host — an alias from the ssh config
        #[arg(required_unless_present = "group", conflicts_with = "group")]
        host: Option<String>,
        /// A folder's full path: every host in it and its sub-folders
        #[arg(long = "group", value_name = "PATH")]
        group: Option<String>,
        /// Another account (needs a connection as root, or the account itself)
        #[arg(long, value_name = "USER", conflicts_with = "all_users")]
        user: Option<String>,
        /// Every account of the server (needs a connection as root)
        #[arg(long, conflicts_with = "group")]
        all_users: bool,
        /// Read the secrets from standard input instead of the terminal
        ///
        /// For the vault's master password and the host's password.
        #[arg(long)]
        stdin: bool,
    },
    /// Add a public key to a host
    ///
    /// Give the key with `--key` (file), `--vault` (a key of this computer) or `--line`. Private keys are refused.
    Add {
        /// The host — an alias from the ssh config
        #[arg(required_unless_present = "group", conflicts_with = "group")]
        host: Option<String>,
        /// A folder's full path: add to every host in it and its sub-folders
        #[arg(long = "group", value_name = "PATH")]
        group: Option<String>,
        /// A public key file
        #[arg(long, value_name = "FILE", conflicts_with_all = ["vault", "line"])]
        key: Option<PathBuf>,
        /// A key of this machine, by name (`<name>.pub` beside the ssh config)
        #[arg(long, value_name = "NAME", conflicts_with = "line")]
        vault: Option<String>,
        /// The public key line itself
        #[arg(long, value_name = "TEXT")]
        line: Option<String>,
        /// Options for the key line, such as `from="192.0.2.0/24"`
        #[arg(long, value_name = "OPTIONS")]
        options: Option<String>,
        /// Another account (needs a connection as root)
        #[arg(long, value_name = "USER")]
        user: Option<String>,
        /// Show what would happen and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Read the secrets from standard input instead of the terminal
        ///
        /// For the vault's master password and the host's password.
        #[arg(long)]
        stdin: bool,
    },
    /// Remove a key from a host, by fingerprint
    ///
    /// Other lines are kept byte for byte. Removing the last key of your account, or the key you connect with without another working one, is refused.
    Remove {
        /// The host — an alias from the ssh config
        #[arg(required_unless_present = "group", conflicts_with = "group")]
        host: Option<String>,
        /// A folder's full path: remove from every host in it and its sub-folders
        #[arg(long = "group", value_name = "PATH")]
        group: Option<String>,
        /// The key's fingerprint, `SHA256:...` (repeat it for several keys)
        #[arg(long, value_name = "SHA256:...", required = true)]
        fingerprint: Vec<String>,
        /// Another account (needs a connection as root)
        #[arg(long, value_name = "USER")]
        user: Option<String>,
        /// Allow removing the last key of the account you are connected as
        #[arg(long)]
        allow_empty: bool,
        /// Show what would happen and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Read the secrets from standard input instead of the terminal
        ///
        /// For the vault's master password and the host's password.
        #[arg(long)]
        stdin: bool,
    },
}

impl RemoteKeyAction {
    /// Whether the person said `--stdin`.
    pub fn stdin(&self) -> bool {
        match self {
            RemoteKeyAction::List { stdin, .. }
            | RemoteKeyAction::Add { stdin, .. }
            | RemoteKeyAction::Remove { stdin, .. } => *stdin,
        }
    }
}

impl KeyAction {
    /// Whether the person said `--stdin`.
    ///
    /// The flag means **the secrets come from standard input** — the vault's
    /// master password and the host's password — and it is read out of the
    /// action here so that the command has **one** answer to the question
    /// instead of four call sites each matching on their own variant.
    pub fn stdin(&self) -> bool {
        match self {
            KeyAction::Rotate { stdin, .. }
            | KeyAction::Install { stdin, .. }
            | KeyAction::Status { stdin, .. }
            | KeyAction::Folder { stdin, .. }
            | KeyAction::Generate { stdin, .. } => *stdin,
            KeyAction::Remote { action } => action.stdin(),
        }
    }

    /// Whether the person said `--remember`.
    ///
    /// `None` for the two commands that do not connect at all: there is no
    /// password to remember in `status` and `folder`.
    pub fn remember(&self) -> Option<bool> {
        match self {
            KeyAction::Rotate { remember, .. } | KeyAction::Install { remember, .. } => {
                Some(*remember)
            }
            KeyAction::Status { .. } | KeyAction::Folder { .. } => None,
            // **No password and no host**: `generate` writes a key on this
            // machine and asks for nothing but a passphrase.
            KeyAction::Generate { .. } => None,
            // Remote edits ask for a saved password, never to remember one.
            KeyAction::Remote { .. } => Some(false),
        }
    }
}

/// The user's home directory.
///
/// **Windows has no `HOME` variable** — it has `USERPROFILE`, and for network
/// profiles `HOMEDRIVE` + `HOMEPATH`. This used to be `env::var_os("HOME")` with
/// a quiet fallback to `"."`, so on Windows `emuterra` looked for
/// `.\.ssh\config`: a relative path that does not exist. The proof — the output
/// of a real Windows binary before the fix:
/// ```text
/// PS> emt validate
/// ✗ .\.ssh\config does not exist
///   create it, or point --config at an existing file
/// ```
///
/// That is a **silent** fault: the message claims the file does not exist, when
/// in fact the place it was looked for was wrong, and the message itself repeats
/// the wrong path. On top of that `emt validate --ssh-config <p>`
/// **silently ignored** the flag and looked at the default path, and the advice
/// in the message pointed at `--config`, which is the path to `settings.toml` —
/// two separate defects at the same place.
///
/// There is deliberately no "nice" fallback, not even on Unix: without a known
/// home directory there is no correct default path, so we tell the user instead
/// of guessing `"/"` or `"."`.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let from_profile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty());
        if from_profile.is_some() {
            return from_profile;
        }
        // A network profile has no `USERPROFILE`, but it has both halves of the
        // path.
        match (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
            (Some(d), Some(p)) if !d.is_empty() && !p.is_empty() => Some(PathBuf::from(d).join(p)),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    }
}

/// The default path to the ssh config, for an **already determined** home
/// directory.
///
/// Separate from [`home_dir`] so that it can be tested without touching the
/// environment, and because "what we do when home is unknown" is a decision that
/// must not quietly develop inside an `Option`.
fn default_ssh_config(home: Option<PathBuf>) -> Result<PathBuf, String> {
    match home {
        // An empty directory is **not** a directory: on a network Windows profile
        // an empty `USERPROFILE` means that the answer does not exist, and
        // `PathBuf::new()` would quietly join into a relative `.ssh/config`.
        // The check is here, not in `home_dir`, so that the invariant holds for
        // every caller — the first test of this family is exactly that and caught
        // it.
        Some(h) if !h.as_os_str().is_empty() => Ok(h.join(".ssh").join("config")),
        _ => Err(
            "cannot determine the home directory; pass --ssh-config with the path to your ssh config"
                .to_string(),
        ),
    }
}

/// The path to the ssh config: `--ssh-config`, otherwise `<home>/.ssh/config`.
///
/// Returns a fault instead of guessing: see [`home_dir`] for why quiet guessing
/// was expensive here.
pub fn resolve_ssh_config(explicit: Option<&std::path::Path>) -> Result<PathBuf, String> {
    match explicit {
        Some(p) => Ok(p.to_path_buf()),
        // `EMUTERRA_SSH_CONFIG` is the same rule `Paths::ssh_config_file` has
        // (`--ssh-config` still wins over it): every command resolves the file
        // one way, not only `doctor`.
        None => match std::env::var_os("EMUTERRA_SSH_CONFIG").filter(|p| !p.is_empty()) {
            Some(p) => Ok(PathBuf::from(p)),
            None => default_ssh_config(home_dir()),
        },
    }
}

/// The depth bound of a `ProxyJump` chain, from the settings.
///
/// The **settings** and not the schema's default: the bound is a setting, and
/// a person who raised it must see the chain they raised it for. A settings
/// file that cannot be read is the schema's default, because the schema's
/// default is what the program does without a file.
///
/// The settings come from **the one loader** ([`Ctx::settings_lenient`]), so a
/// `--profile` that raises the bound raises it here too — and a profile that
/// is not there is a fault and not a silent default.
pub fn jump_max_depth(ctx: &Ctx) -> Result<usize, SettingsError> {
    let settings = ctx.settings_lenient()?;
    Ok(settings
        .get_int("ssh.jump_max_depth")
        .unwrap_or_else(|| emuterra_session::defaults::default_i64("ssh.jump_max_depth"))
        .max(1) as usize)
}

/// Loads the ssh config in a way that is shared by all subcommands.
///
/// It also returns `ResolveOpts`: a relative `Include` path is resolved
/// **relative to the directory the config was loaded from**, not to
/// `$HOME/.ssh`, so `resolve_with` has to know that directory. `Include` is
/// **not** resolved at load time — that is what `resolve`/`scan_all` do.
pub fn load_ssh_config(
    path: &std::path::Path,
) -> (
    emuterra_sshconf::ParsedConfig,
    emuterra_sshconf::ResolveOpts,
) {
    let dir = path.parent().unwrap_or(path).to_path_buf();
    let opts = emuterra_sshconf::ResolveOpts::new(dir);
    (emuterra_sshconf::IncludeLoader::parse(path).0, opts)
}

#[cfg(test)]
mod tests {
    use super::{default_ssh_config, home_dir, resolve_ssh_config};
    use std::path::{Path, PathBuf};

    #[test]
    fn an_explicit_path_is_used_as_given() {
        let p = PathBuf::from("/etc/ssh/sshd_config");
        assert_eq!(resolve_ssh_config(Some(&p)).unwrap(), p);
    }

    /// A relative path the user **himself** named has to get through: he named
    /// the relation to his own current directory, and we do not know better.
    #[test]
    fn an_explicit_relative_path_passes_because_the_user_named_it() {
        let p = PathBuf::from("ssh/config");
        assert_eq!(resolve_ssh_config(Some(&p)).unwrap(), p);
    }

    /// This is the source of the Windows fault: without a known home directory
    /// the old code returned `.\.ssh\config` and reported "the file does not
    /// exist".
    #[test]
    fn without_home_it_fails_properly_instead_of_guessing_a_relative_path() {
        let e = default_ssh_config(None).unwrap_err();
        assert!(
            e.contains("--ssh-config"),
            "the message has to say what the user can do, not only what happened: {e}"
        );
        assert!(
            !e.contains(".ssh"),
            "the message must not claim a path we are unable to determine"
        );
    }

    /// The default path has to be **absolute on the platform the test runs on**.
    ///
    /// An earlier version of this test hard-coded `/home/tine`, which is absolute on
    /// Unix and **not** on Windows: there an absolute path needs a drive prefix or a
    /// UNC share, so `/home/tine` joined `.ssh\config` into `/home/tine\.ssh\config`
    /// and `is_absolute()` said no —
    ///
    /// ```text
    /// thread 'the_default_path_is_absolute_and_ends_with_the_file_name' panicked:
    /// the default path must be absolute: "/home/tine\\.ssh\\config"
    /// ```
    ///
    /// (run 39171571981, `test-windows` job 117805548128). **The production code
    /// is not involved and is correct**: [`home_dir`] reads `USERPROFILE` on
    /// Windows, falling back to `HOMEDRIVE` + `HOMEPATH`, and never `HOME` — which
    /// is what the Windows defect that this test was written for was. The defect
    /// is a Unix literal in a test that is compiled on three platforms, and the
    /// `assert_eq!` on the whole path had the same fault: `PathBuf::from("/home/
    /// tine/.ssh/config")` is a different string from `home.join(".ssh").join(
    /// "config")` the moment the separator changes.
    ///
    /// [`std::env::temp_dir`] is the home here because it is the one directory
    /// that is absolute on all three platforms without being a constant written in
    /// this file, and nothing is created in it — the test only joins onto it. Its
    /// own absoluteness is asserted first, because a machine whose `TMP` is
    /// relative would otherwise fail this test for a reason that has nothing to do
    /// with the code under test.
    #[test]
    fn the_default_path_is_absolute_and_ends_with_the_file_name() {
        let home = std::env::temp_dir();
        assert!(
            home.is_absolute(),
            "the temporary directory must be absolute for this test to mean anything: {home:?}"
        );

        let p = default_ssh_config(Some(home.clone())).unwrap();
        assert!(p.is_absolute(), "the default path must be absolute: {p:?}");
        // `join` rather than a literal, so the expected path carries **this**
        // platform's separator instead of the one that was hard-coded before.
        assert_eq!(p, home.join(".ssh").join("config"));
        assert_eq!(
            p.file_name(),
            Some(std::ffi::OsStr::new("config")),
            "it has to end in the file `config`"
        );
    }

    /// An empty `HOME`/`USERPROFILE` is not "an empty directory that exists" — on
    /// a network profile an empty value means that the answer does not exist.
    #[test]
    fn an_empty_home_is_treated_as_no_answer() {
        assert!(default_ssh_config(Some(PathBuf::new())).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn home_comes_from_userprofile_and_not_home() {
        // Windows has no `HOME`; the claim that used to stand here was false.
        assert!(
            std::env::var_os("HOME").is_none() || std::env::var_os("USERPROFILE").is_some(),
            "on Windows home has to come from `USERPROFILE`"
        );
        let h = home_dir().expect("Windows has to have `USERPROFILE`");
        assert!(h.is_absolute(), "home on Windows has to be absolute: {h:?}");
    }

    #[cfg(not(windows))]
    #[test]
    fn home_comes_from_the_home_variable() {
        let h = home_dir().expect("a Unix environment has `HOME`");
        assert!(h.is_absolute(), "home on Unix has to be absolute: {h:?}");
    }

    /// The end state: the default path is never relative and never empty.
    /// Protection against reintroducing the quiet fallback to `"."`.
    #[test]
    fn the_default_path_is_never_relative() {
        if let Ok(p) = resolve_ssh_config(None) {
            assert!(
                p.is_absolute(),
                "the default path must never be relative: {p:?}"
            );
            assert_ne!(p, Path::new("."), "`.` was the exact symptom of the bug");
        }
    }
}
