//! `emt ssh` — the **interactive** half of an SSH client.
//!
//! ## What it is
//!
//! ```text
//! emt ssh [flags] HOST [CMD…]
//! ```
//!
//! Without a command it opens a **session**: the terminal's own input goes to
//! the remote, the remote's output comes back, and the terminal is put in
//! **raw mode** for the life of the session — restored when the session ends
//! and by the panic hook while it lives (`emuterra-ptyx`'s `RawMode`).
//!
//! With a command it runs **that command** and prints what it printed — the
//! same shape as `emt exec`, and the exit code is the **remote's**.
//!
//! ## The flags
//!
//! The flags are OpenSSH's: `-p`, `-l`, `-i`, `-F`, `-J` and every `-o
//! Key=Value` (read by `crate::ssh_args`, the resolver's command-line layer),
//! plus the three that belong to a session: **`-t` / `-tt`** (a terminal, even
//! when the standard input is not one), **`-T`** (no terminal at all) and
//! **`-N`** (no shell).
//!
//! The **forwards** are OpenSSH's too: **`-L`**, **`-R`** and **`-D`** run a
//! forward for the life of the session, and the config's own
//! `LocalForward`, `RemoteForward` and `DynamicForward` run beside them (the
//! command line **adds** to the config, it does not replace it).
//!
//! This program's own: **`--record FILE`** (the session's output bytes, never
//! its input), **`--headless`**, **`--gui`** and **`--expose`** (the person's
//! answer to "this bind is outside the loopback").
//!
//! ## The rules that are decisions
//!
//! * **A terminal when the standard input is one** — OpenSSH's default. A
//!   pipe gets no terminal, and the remote's line discipline does the line
//!   editing.
//! * **`-N` is "no shell"**: the session's forwards are what keeps the
//!   command open, and a `-N` with **no** forward at all is refused — there
//!   is nothing to keep open. A forward outside the loopback needs the
//!   person's answer (`--expose`), the same answer the panel's tunnels ask
//!   for.
//! * **`--record` writes the output and never the input**: a password typed at
//!   a remote prompt is input.
//! * **A host whose config carries a directive this build does not honour is
//!   refused before the dial** — through the core's one function,
//!   `prepare_target`, which the window's connect uses as well.
//! * **`cli.ssh_default`** says where the session opens: `headless` is this
//!   program, `gui` is the **running window**, and `auto` is **by asking** —
//!   the window when one is running and this program when none is.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex};

use emuterra_core::chain::Hop;
use emuterra_core::connect::ConnectOptions;
use emuterra_core::connect::WindowSize;
use emuterra_core::host_key::{HostKeyDecider, KnownHostsVerifier};
use emuterra_core::kbdint::{KbdIntOptions, KbdIntSource};
use emuterra_core::passphrase::KeyringPassphraseSource;
use emuterra_core::password::{KeyringPasswordSource, PasswordAsker, SessionCache};
use emuterra_core::target::{
    prepare_target, ConfigForwards, ConfigTargetResolver, ConnectTarget, TargetProvider,
};
use emuterra_core::{
    connect_exec, connect_exec_channel, connect_without_pty, AddKeysPolicy, ConnectError,
    SyncSession,
};
use emuterra_secrets::SecretStore;
use emuterra_sshconf::ResolvedHost;

use crate::host_key_tty::TtyDecider;
use crate::{Ctx, EXIT_CONFIG, EXIT_CONNECT, EXIT_NOT_FOUND, EXIT_USAGE};

/// Whether the session asks the remote for a **terminal**.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pty {
    /// As OpenSSH: a terminal when the standard input is one.
    #[default]
    Auto,
    /// `-t` and `-tt`: a terminal, always.
    Force,
    /// `-T`: no terminal at all.
    Never,
}

/// Where the session opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Launch {
    /// `cli.ssh_default`: the setting's word decides.
    #[default]
    Setting,
    /// `--headless`: this program.
    Headless,
    /// `--gui`: the window.
    Gui,
    /// `cli.ssh_default = auto`: **the window when one is running**, and this
    /// program when none is.
    ///
    /// The word of the setting is "by asking", and the question is asked of
    /// the **socket**: a window that answers is a window that runs.
    Auto,
}

/// The arguments of `emt ssh`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshArgs {
    /// The host — an alias of the ssh config, or an address.
    pub host: String,
    /// The command to run — empty means "the remote's own shell".
    pub command: Vec<String>,
    /// The port (`-p`).
    pub port: Option<u16>,
    /// The user (`-l`).
    pub user: Option<String>,
    /// The identity file (`-i`).
    pub identity_file: Option<PathBuf>,
    /// The configuration file (`-F`).
    pub config_file: Option<PathBuf>,
    /// The jump host (`-J`)
    ///
    /// Replaces each host's `ProxyJump` for this run.
    pub jump_host: Option<String>,
    /// The `-o Key=Value` options.
    pub options: Vec<(String, String)>,
    /// The **forwards** the command line asks for — `-L`, `-R` and `-D`.
    pub forwards: Vec<crate::ssh_args::ForwardFlag>,
    /// `--expose`: the person's answer to "this bind is outside the
    /// loopback".
    ///
    /// It is the **same** answer the panel's tunnels ask for
    /// (`emt tunnel add --expose`): one rule and not two doors.
    pub expose: bool,
    /// Whether a terminal is asked for.
    pub pty: Pty,
    /// `-N`: no shell.
    pub no_shell: bool,
    /// `--record FILE`: the session's output bytes.
    pub record: Option<PathBuf>,
    /// Where the session opens.
    pub launch: Launch,
}

/// What the flags of `emt ssh` said.
pub enum Parsed {
    /// The person asked for the **help**.
    Help,
    /// The arguments of the command.
    ///
    /// **Boxed** because the other variant is empty and this one is 224 bytes
    /// on the Windows target: a `large_enum_variant` that only the Windows
    /// build sees.
    Args(Box<SshArgs>),
}

/// What a session produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshResult {
    /// The exit code.
    pub code: u8,
    /// What is printed on **stderr** — empty when there is nothing to say.
    pub message: String,
}

impl SshResult {
    /// A fault: a sentence and a code.
    fn fault(message: impl Into<String>, code: u8) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The usage of `emt ssh` — what `--help` prints.
pub fn usage() -> String {
    let mut text = String::new();
    text.push_str("emt ssh [flags] HOST [CMD…]\n\n");
    text.push_str("  opens a session on a host, or runs a command on it\n");
    text.push_str("  a terminal is asked for when the standard input is one\n\n");
    text.push_str("the flags:\n");
    text.push_str("  -p, --port PORT        the port (the config's Port is used without it)\n");
    text.push_str("  -l, --user USER        the user\n");
    text.push_str("  -i, --identity-file F  the private key to offer\n");
    text.push_str("  -F, --config FILE      the ssh config to read\n");
    text.push_str("  -J, --jump-host HOP    the jump host\n");
    text.push_str("  -o, --option K=V       one directive, as in the config\n");
    text.push_str("  -t, -tt                ask for a terminal, even without one\n");
    text.push_str("  -T                     ask for no terminal at all\n");
    text.push_str("  -N                     no shell — the forwards keep the session open\n");
    text.push_str("  -L [bind:]port:host:port   forward a local port to the host\n");
    text.push_str("  -R [bind:]port:host:port   ask the host to forward a port\n");
    text.push_str("  -D [bind:]port              a SOCKS5 proxy on this machine\n");
    text.push_str("      --expose            confirm a bind outside the loopback\n");
    text.push_str("      --record FILE      write the session's output to FILE\n");
    text.push_str("      --headless         open the session in this program\n");
    text.push_str("      --gui              open the session in the running window\n");
    text.push('\n');
    text.push_str("the short flags are off when `cli.ssh_compat` is false\n");
    text
}

/// Reads the flags of `emt ssh` and answers the code of a refusal.
pub fn parse_args(ctx: &Ctx, args: &[String]) -> Result<Parsed, u8> {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let style = crate::cmd_exec::exit_style(&settings);
    let compat = settings.bool_or_default("cli.ssh_compat");

    // **This program's own flags** are read here and not by the shared
    // parser: `crate::ssh_args` is the resolver's command-line layer, and
    // `--record` is not a directive.
    let mut own = SshArgs::default();
    let mut rest: Vec<String> = Vec::new();
    let mut host_seen = false;
    let mut index = 0;
    while index < args.len() {
        let word = args[index].clone();
        index += 1;
        if !host_seen {
            if let Some(()) = read_own_flag(&word, args, &mut index, &mut own, compat)? {
                continue;
            }
            if !word.starts_with('-') {
                host_seen = true;
            }
        }
        rest.push(word);
    }

    match crate::ssh_args::parse(&rest, compat) {
        Ok(parsed) => {
            if parsed.help {
                return Ok(Parsed::Help);
            }
            own.host = parsed.host;
            own.command = parsed.command;
            own.port = parsed.port;
            own.user = parsed.user;
            own.identity_file = parsed.identity_file;
            own.config_file = parsed.config_file;
            own.jump_host = parsed.jump_host;
            own.options = parsed.options;
            own.forwards = parsed.forwards;
            own.expose = parsed.expose;
            Ok(Parsed::Args(Box::new(own)))
        }
        Err(refusal) => {
            eprintln!("✗ {}", refusal.sentence());
            Err(crate::cmd_exec::own_code(&style, EXIT_USAGE))
        }
    }
}

/// Reads one of **this program's own** flags.
///
/// `Ok(Some(()))` means the word was one of them; `Ok(None)` means it was not
/// and belongs to the shared parser.
fn read_own_flag(
    word: &str,
    args: &[String],
    index: &mut usize,
    own: &mut SshArgs,
    compat: bool,
) -> Result<Option<()>, u8> {
    let style = crate::cmd_exec::exit_style(&emuterra_session::Settings::default());
    match word {
        "--record" => {
            let value = args.get(*index).cloned().ok_or_else(|| {
                eprintln!("✗ {}", crate::i18n::t("cmd.ssh.record-needs-file"));
                EXIT_USAGE
            })?;
            *index += 1;
            own.record = Some(PathBuf::from(value));
            Ok(Some(()))
        }
        "--gui" => {
            own.launch = Launch::Gui;
            Ok(Some(()))
        }
        "--headless" => {
            own.launch = Launch::Headless;
            Ok(Some(()))
        }
        _ => {
            let Some(rest) = word.strip_prefix('-') else {
                return Ok(None);
            };
            if word.starts_with("--") || rest.is_empty() {
                return Ok(None);
            }
            // The **short** forms are off when `cli.ssh_compat` is off.
            if !compat {
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with("cmd.ssh.short-flags-off", &[("flags", rest)])
                );
                return Err(crate::cmd_exec::own_code(&style, EXIT_USAGE));
            }
            // **Only the session's own letters** are read here: `-t`, `-tt`
            // and `-T` ask for a terminal, `-N` asks for no shell. Every other
            // short flag is OpenSSH's and belongs to the **shared** parser, so
            // the word is handed back untouched.
            if !rest.chars().all(|letter| matches!(letter, 't' | 'T' | 'N')) {
                return Ok(None);
            }
            for letter in rest.chars() {
                match letter {
                    't' => own.pty = Pty::Force,
                    'T' => own.pty = Pty::Never,
                    'N' => own.no_shell = true,
                    _ => unreachable!("the letters were checked above"),
                }
            }
            Ok(Some(()))
        }
    }
}

/// Where the session's **input** comes from.
pub trait Input: Send + 'static {
    /// Reads up to `buf.len()` bytes. `Ok(0)` means the input is **over**.
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize>;
    /// Whether that place is a **terminal**.
    fn is_terminal(&self) -> bool {
        false
    }
}

/// The terminal the session is typed into: its size and the **changes** of it.
pub trait Screen: Send {
    /// The size, in `(cols, rows)`.
    fn size(&mut self) -> Option<(u16, u16)>;
    /// The new size, when it changed since the last call.
    fn changed(&mut self) -> Option<(u16, u16)>;
}

/// The **seams** of a session — the parts a test has to choose.
///
/// The store and the reader are seams because the product's store is the OS
/// keyring and the product's reader is the real standard input, and a test
/// that wrote into either would be a test that changes the world.
pub struct Seams {
    /// The credential store.
    pub store: Arc<dyn SecretStore>,
    /// The trust decision.
    pub decider: Arc<dyn HostKeyDecider>,
    /// Where the **password** is read from — the terminal.
    pub password_input: Arc<Mutex<Box<dyn Read + Send>>>,
    /// Whether that place is a terminal.
    pub password_input_is_terminal: bool,
    /// Where the messages go (the password's prompt).
    pub notes: Arc<Mutex<dyn FnMut(String) + Send>>,
    /// The session's input.
    pub input: Box<dyn Input>,
    /// The terminal's size.
    pub screen: Box<dyn Screen>,
    /// Where the session's **output** goes.
    pub output: Box<dyn Write + Send>,
    /// The **record**: the output bytes, never the input.
    pub record: Option<Box<dyn Write + Send>>,
}

/// Runs the session and answers the code.
pub fn run(ctx: &Ctx, args: &SshArgs) -> u8 {
    // **The window's path first**, and before anything else: it asks for **no**
    // credential — the window asks the person itself — so this command must
    // not even open the store (which would ask for the vault's passphrase).
    let settings = ctx.settings_lenient().unwrap_or_default();
    if the_window_path(ctx, args, &settings) {
        let style = crate::cmd_exec::exit_style(&settings);
        let result = open_in_the_window(ctx, args, &style);
        if !result.message.is_empty() {
            eprint!("{}", result.message);
        }
        return result.code;
    }
    let store =
        crate::store::selected(ctx, Arc::new(crate::store::TtyUnlocker::from_stdin())).store;
    let terminal = crate::store::stdin_is_a_terminal();
    let notes: Arc<Mutex<dyn FnMut(String) + Send>> = Arc::new(Mutex::new({
        let stderr = std::io::stderr();
        move |line: String| {
            let mut stderr = stderr.lock();
            let _ = writeln!(stderr, "{line}");
        }
    }));
    let output = Box::new(std::io::stdout());
    let record_file = open_record(args.record.as_deref());
    let mut seams = Seams {
        store,
        decider: Arc::new(
            TtyDecider::from_stdin()
                .with_policy(crate::host_key_tty::changed_key_policy(&settings))
                .with_opt_in_hosts(crate::host_key_tty::changed_key_opt_in_hosts(&settings)),
        ),
        password_input: Arc::new(Mutex::new(Box::new(std::io::stdin()))),
        password_input_is_terminal: terminal,
        notes: Arc::clone(&notes),
        input: Box::new(StdinInput { terminal }),
        screen: Box::new(LocalScreen::from_settings(&settings)),
        output,
        record: record_file.map(|file| Box::new(file) as Box<dyn Write + Send>),
    };

    // The **raw mode** is a guard: it is restored when it is dropped and by the
    // panic hook while it lives, so a terminal is never left in raw mode.
    let _raw = if terminal {
        emuterra_ptyx::terminal::RawMode::enter().ok()
    } else {
        None
    };

    let result = session_with(ctx, args, &mut seams);
    if !result.message.is_empty() {
        eprint!("{}", result.message);
    }
    result.code
}

/// Opens the **record** file, when there is one.
fn open_record(path: Option<&std::path::Path>) -> Option<std::fs::File> {
    let path = path?;
    match std::fs::File::create(path) {
        Ok(file) => Some(file),
        Err(error) => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with(
                    "cmd.ssh.record-failed",
                    &[
                        ("file", &path.display().to_string()),
                        ("why", &error.to_string()),
                    ],
                )
            );
            None
        }
    }
}

/// Runs a session and hands back what it produced — the shape a test reads.
pub fn session_with(ctx: &Ctx, args: &SshArgs, seams: &mut Seams) -> SshResult {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => return SshResult::fault(format!("✗ {error}\n"), EXIT_CONFIG),
    };
    let style = crate::cmd_exec::exit_style(&settings);

    // **Where the session opens**: `cli.ssh_default`, and the flags that say
    // it outright. The decision is the one helper's, and the window's path
    // asks for no credential at all.
    if the_window_path(ctx, args, &settings) {
        return open_in_the_window(ctx, args, &style);
    }

    // **`-N`** is not refused here any more: the flag means "no shell", and
    // what keeps the session open is a **forward** — the config's or the
    // command line's. The refusal is below, where the forwards are known.

    // The **configuration file**: `-F` names one, and the whole resolution is
    // read from it.
    let config_path = match args
        .config_file
        .clone()
        .map(Ok)
        .unwrap_or_else(|| crate::resolve_ssh_config(ctx.ssh_config.as_deref()))
    {
        Ok(path) => path,
        Err(message) => {
            return SshResult::fault(
                format!("✗ {message}\n"),
                crate::cmd_exec::own_code(&style, EXIT_CONFIG),
            )
        }
    };

    if !crate::cmd_transfer::host_is_known(&config_path, ctx.bookmarks_path.as_deref(), &args.host)
    {
        return SshResult::fault(
            format!(
                "✗ there is no host named {}\n  the hosts are the ones in {}\n",
                args.host,
                config_path.display()
            ),
            crate::cmd_exec::own_code(&style, EXIT_NOT_FOUND),
        );
    }

    let target = ConnectTarget {
        name: args.host.clone(),
        port: args.port,
        user: args.user.clone(),
        policy: None,
        command_line: command_line(args),
    };
    let resolver =
        ConfigTargetResolver::new(&config_path).with_saved_hosts(ctx.bookmarks_path.clone());
    let depth = crate::jump_max_depth(ctx).unwrap_or(5);

    // The **terminal**: OpenSSH's default is a terminal when the standard
    // input is one, and a command gets none unless `-t` says so.
    let terminal_input = seams.input.is_terminal();
    let wants_pty = match args.pty {
        Pty::Force => true,
        Pty::Never => false,
        Pty::Auto => terminal_input && args.command.is_empty(),
    };

    // ── a command ────────────────────────────────────────────────────────────
    if !args.command.is_empty() {
        return run_a_command(
            ctx, args, &settings, &style, &target, &resolver, depth, wants_pty, seams,
        );
    }

    // ── a session ───────────────────────────────────────────────────────────
    //
    // The **rules** — the resolution, the refusal of a directive this build
    // does not honour and the validation of the chain — are the core's
    // one function, so the window and this command refuse the same hosts.
    let prepared = match prepare_target(&target, &resolver, depth, ConfigForwards::Start) {
        Ok(prepared) => prepared,
        Err(error) => {
            let code = match error {
                emuterra_core::TargetError::Unsupported { .. } => EXIT_USAGE,
                emuterra_core::TargetError::ForwardsNotStarted { .. } => EXIT_USAGE,
                emuterra_core::TargetError::Chain(_) => EXIT_USAGE,
                emuterra_core::TargetError::Connect(_) => EXIT_CONNECT,
            };
            return SshResult::fault(
                format!("✗ {error}\n"),
                crate::cmd_exec::own_code(&style, code),
            );
        }
    };
    // The **chain**: a host behind a jump host is dialled **through** the
    // hop, and the core's one function opens it (`open_target_with_forwards`
    // below). Two shapes are still refused, and both are refused **before**
    // anything is dialled:
    //
    // * **`-T`** — a session without a terminal. The chain's last hop opens a
    //   terminal channel, and a chain without a terminal is a second answer
    //   to "what is a terminal".
    // * **`-N`** — no shell at all: the forwards are the session, and a
    //   forward is opened on a connection of its own, which does not travel
    //   through the hop.
    if prepared.chain.len() > 1 && !wants_pty {
        return SshResult::fault(
            "✗ a session through a jump host needs a terminal\n  \
             `-T` (no terminal) is not supported with a jump host\n",
            crate::cmd_exec::own_code(&style, EXIT_USAGE),
        );
    }
    if prepared.chain.len() > 1 && args.no_shell {
        return SshResult::fault(
            "✗ `-N` is not supported with a jump host\n  \
             a forward is opened on a connection of its own\n",
            crate::cmd_exec::own_code(&style, EXIT_USAGE),
        );
    }

    // ── the forwards ───────────────────────────────────────────────────────
    //
    // The **config's** directives and the **command line's** flags are **one
    // rule**, and they are **added to each other**: OpenSSH's command line
    // adds a forward, it does not replace the ones the config names.
    let forwards = match forwards_of(args, &prepared) {
        Ok(forwards) => forwards,
        Err(reason) => {
            return SshResult::fault(
                format!("✗ {reason}\n"),
                crate::cmd_exec::own_code(&style, EXIT_USAGE),
            )
        }
    };

    // **`-N`**: no shell — and nothing to keep the session open without a
    // forward.
    if args.no_shell && forwards.is_empty() {
        return SshResult::fault(
            "✗ `-N` needs something to keep open\n  \
             give a forward with `-L`, `-R` or `-D`, or put one in the config\n",
            crate::cmd_exec::own_code(&style, EXIT_USAGE),
        );
    }

    let window = seams.screen.size().unwrap_or((80, 24));
    let provider = Arc::new(
        CliProvider::new(seams, &settings, ctx.bookmarks_path.clone())
            .with_explicit_identity(args.identity_file.is_some())
            .with_timeout_override(ctx.timeout),
    );

    // **`-N`**: no shell at all — the forwards **are** the session, and the
    // command stays until they are stopped.
    if args.no_shell {
        let running = match start_forwards(
            args,
            &forwards,
            resolver,
            Arc::clone(&provider) as Arc<dyn emuterra_core::target::TargetProvider>,
            &settings,
            Arc::clone(&seams.store),
        ) {
            Ok(running) => running,
            Err(reason) => {
                return SshResult::fault(
                    format!("✗ {reason}\n"),
                    crate::cmd_exec::own_code(&style, EXIT_USAGE),
                )
            }
        };
        return wait_for_the_forwards(running);
    }

    let mut session = if wants_pty {
        let mut opened = match emuterra_core::open_target_with_forwards(
            &target,
            &resolver,
            Arc::clone(&provider) as Arc<dyn emuterra_core::target::TargetProvider>,
            WindowSize::new(u32::from(window.0), u32::from(window.1)),
            depth,
            ConfigForwards::Start,
        ) {
            Ok(opened) => opened,
            Err(error) => {
                let code = match error {
                    emuterra_core::TargetError::Unsupported { .. } => EXIT_USAGE,
                    emuterra_core::TargetError::ForwardsNotStarted { .. } => EXIT_USAGE,
                    emuterra_core::TargetError::Chain(_) => EXIT_USAGE,
                    emuterra_core::TargetError::Connect(_) => EXIT_CONNECT,
                };
                return SshResult::fault(
                    format!("✗ {error}\n"),
                    crate::cmd_exec::own_code(&style, code),
                );
            }
        };
        // Taken **before** the session is moved out of `opened`.
        crate::say_password_reports(std::mem::take(&mut opened.password_reports));
        opened.session
    } else {
        // **`-T`**: a shell with no terminal. The core's own function, so the
        // window and this command open a session the same way.
        let mut source = provider.hop(&target, &prepared.host);
        match connect_without_pty(
            &prepared.host,
            source.passwords,
            source.host_key,
            source.kbdint,
            ConnectOptions {
                passphrases: source.passphrases,
                legacy_algorithms: provider.legacy_algorithms(&target, &prepared.host),
                missing_identity_is_fatal: args.identity_file.is_some(),
                ..Default::default()
            },
        ) {
            Ok(session) => {
                // The hop is up, so the parked answer is committed — **through the
                // same handle** the password path of this hop parked into.
                let reports = source
                    .outcome
                    .take()
                    .map(|outcome| {
                        outcome.connected();
                        outcome.save_reports()
                    })
                    .unwrap_or_default();
                crate::say_password_reports(reports);
                session
            }
            Err(error) => {
                let (code, mut detail) = connect_fault(&error);
                if let Some(outcome) = source.outcome.as_ref() {
                    detail = outcome.explain_auth(&detail);
                }
                return SshResult::fault(
                    format!("✗ {detail}\n"),
                    crate::cmd_exec::own_code(&style, code),
                );
            }
        }
    };

    // **The key that worked is remembered in the bookmark**. A password, a
    // keyboard-interactive exchange and an agent signature name no file, and
    // a bookmark that already names a key is never touched, so the common
    // case writes nothing at all.
    if let Some(path) = ctx.bookmarks_path.as_ref() {
        if let Some(used) = session.link().auth_method() {
            let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());
            if let Err(error) =
                emuterra_core::bookmarks_auth::remember_identity(&store, &args.host, &used)
            {
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with(
                        "cmd.ssh.identity-not-remembered",
                        &[("error", &error.to_string())]
                    )
                );
            }
        }
    }

    // The **forwards** run for the life of the session. They are started
    // **after** the session's own connection, so the password the session
    // asked for is the one the tunnels' connection uses — the provider's
    // cache is the **same** one.
    let _forwards = if forwards.is_empty() {
        None
    } else {
        match start_forwards(
            args,
            &forwards,
            resolver,
            Arc::clone(&provider) as Arc<dyn emuterra_core::target::TargetProvider>,
            &settings,
            Arc::clone(&seams.store),
        ) {
            Ok(running) => Some(running),
            Err(reason) => {
                return SshResult::fault(
                    format!("✗ {reason}\n"),
                    crate::cmd_exec::own_code(&style, EXIT_USAGE),
                )
            }
        }
    };

    pump(&mut session, seams)
}

/// The forwards of the session — the **config's** own directives and the
/// **command line's** flags.
///
/// The rule and the order are the shared module's (OpenSSH's: the command
/// line **adds** a forward, it does not replace the config's).
fn forwards_of(
    args: &SshArgs,
    prepared: &emuterra_core::Prepared,
) -> Result<Vec<emuterra_core::forwards::Forward>, String> {
    crate::forwards::collect(&prepared.forwards, &args.forwards)
}

/// Starts the forwards of the session and says what happened to them.
fn start_forwards(
    args: &SshArgs,
    forwards: &[emuterra_core::forwards::Forward],
    resolver: ConfigTargetResolver,
    provider: Arc<dyn emuterra_core::target::TargetProvider>,
    settings: &emuterra_session::Settings,
    store: Arc<dyn SecretStore>,
) -> Result<emuterra_core::forwards::SessionForwards, String> {
    crate::forwards::start(
        &args.host,
        forwards,
        resolver,
        provider,
        settings,
        store,
        args.expose,
    )
}

/// Waits for the interrupt, while the forwards run.
///
/// The forwards **are** the session: `ssh -N` stays until they are stopped.
fn wait_for_the_forwards(running: emuterra_core::forwards::SessionForwards) -> SshResult {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            return SshResult::fault(
                format!("✗ the wait could not be started: {error}\n"),
                crate::EXIT_GENERAL,
            )
        }
    };
    // The handle is **held** here: it stops the forwards when it is dropped,
    // and it is dropped when this function returns.
    let _running = running;
    runtime.block_on(async {
        loop {
            let stopped = tokio::time::timeout(
                std::time::Duration::from_millis(200),
                tokio::signal::ctrl_c(),
            )
            .await
            .is_ok();
            if stopped {
                eprintln!("emuterra: {}", crate::i18n::t("cmd.ssh.forwards-stopped"));
                return SshResult {
                    code: crate::EXIT_INTERRUPTED,
                    message: String::new(),
                };
            }
        }
    })
}

/// Runs **a command** on the host — the shape `emt exec` has.
#[allow(clippy::too_many_arguments)]
fn run_a_command(
    ctx: &Ctx,
    args: &SshArgs,
    settings: &emuterra_session::Settings,
    style: &crate::cmd_exec::ExitStyle,
    target: &ConnectTarget,
    resolver: &ConfigTargetResolver,
    depth: usize,
    wants_pty: bool,
    seams: &mut Seams,
) -> SshResult {
    let prepared = match prepare_target(target, resolver, depth, ConfigForwards::Start) {
        Ok(prepared) => prepared,
        Err(error) => {
            let code = match error {
                emuterra_core::TargetError::Unsupported { .. } => EXIT_USAGE,
                emuterra_core::TargetError::ForwardsNotStarted { .. } => EXIT_USAGE,
                emuterra_core::TargetError::Chain(_) => EXIT_USAGE,
                emuterra_core::TargetError::Connect(_) => EXIT_CONNECT,
            };
            return SshResult::fault(
                format!("✗ {error}\n"),
                crate::cmd_exec::own_code(style, code),
            );
        }
    };
    // The **chain**: a command through a jump host is opened by the core's
    // own function (`connect_chain_command` / `connect_chain_run`), so the
    // hop's trust decision and the hop's password are the hop's own.
    let command = args.command.join(" ");

    // The **input**: the standard input goes to the command. A terminal is
    // not read — a person at a terminal is not piping a file into it.
    let chunk = settings.num_or_default("cli.io_chunk_bytes").max(4096.0) as usize;
    let input = if seams.input.is_terminal() {
        Vec::new()
    } else {
        let mut bytes = Vec::new();
        let mut block = vec![0u8; chunk.max(1)];
        loop {
            match seams.input.read(&mut block) {
                Ok(0) => break,
                Ok(n) => bytes.extend_from_slice(&block[..n]),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return SshResult::fault(
                        format!("✗ the input could not be read: {error}\n"),
                        crate::cmd_exec::own_code(style, EXIT_CONFIG),
                    )
                }
            }
        }
        bytes
    };

    // A command on a **terminal** (`-t`) is a channel of its own, so the
    // output is printed while the command runs. The **status** is not read
    // there: the core's one-shot path is the one that has it.
    if wants_pty {
        let window = seams.screen.size().unwrap_or((80, 24));
        let provider = Arc::new(
            CliProvider::new(seams, settings, ctx.bookmarks_path.clone())
                .with_explicit_identity(args.identity_file.is_some())
                .with_timeout_override(ctx.timeout),
        );
        let mut session = if prepared.chain.len() > 1 {
            // **Through the chain**: the last hop opens the channel of the
            // command, and the hops stay alive for the life of the session.
            let hops = Arc::new(emuterra_core::ChainProvider::new(
                target.clone(),
                Arc::clone(&provider) as Arc<dyn emuterra_core::target::TargetProvider>,
            ));
            let session = match emuterra_core::connect_chain_command(
                prepared.chain.clone(),
                &command,
                Some(WindowSize::new(u32::from(window.0), u32::from(window.1))),
                Arc::clone(&hops) as Arc<dyn emuterra_core::HopProvider>,
            ) {
                Ok(session) => session,
                Err(error) => {
                    let (code, detail) = connect_fault(&error);
                    return SshResult::fault(
                        format!("✗ {detail}\n"),
                        crate::cmd_exec::own_code(style, code),
                    );
                }
            };
            crate::say_password_reports(hops.password_reports());
            session
        } else {
            let hop = provider.hop(target, &prepared.host);
            match connect_exec_channel(
                &prepared.host,
                &command,
                Some(WindowSize::new(u32::from(window.0), u32::from(window.1))),
                hop.passwords,
                hop.host_key,
                hop.kbdint,
                ConnectOptions {
                    passphrases: hop.passphrases,
                    legacy_algorithms: provider.legacy_algorithms(target, &prepared.host),
                    max_auth_attempts: provider.max_auth_attempts(),
                    missing_identity_is_fatal: args.identity_file.is_some(),
                    ..Default::default()
                },
            ) {
                Ok(session) => session,
                Err(error) => {
                    let (code, detail) = connect_fault(&error);
                    return SshResult::fault(
                        format!("✗ {detail}\n"),
                        crate::cmd_exec::own_code(style, code),
                    );
                }
            }
        };
        if !input.is_empty() {
            let _ = session.write(&input);
        }
        return pump(&mut session, seams);
    }

    let provider = Arc::new(
        CliProvider::new(seams, settings, ctx.bookmarks_path.clone())
            .with_explicit_identity(args.identity_file.is_some())
            .with_timeout_override(ctx.timeout),
    );
    let mut session = if prepared.chain.len() > 1 {
        // **Through the chain**: the session holds the target's connection,
        // and the command is run on a channel of its own — the same shape the
        // direct path has.
        let hops = Arc::new(emuterra_core::ChainProvider::new(
            target.clone(),
            Arc::clone(&provider) as Arc<dyn emuterra_core::target::TargetProvider>,
        ));
        let session = match emuterra_core::connect_chain_run(
            prepared.chain.clone(),
            Arc::clone(&hops) as Arc<dyn emuterra_core::HopProvider>,
        ) {
            Ok(session) => session,
            Err(error) => {
                let (code, detail) = connect_fault(&error);
                return SshResult::fault(
                    format!("✗ {detail}\n"),
                    crate::cmd_exec::own_code(style, code),
                );
            }
        };
        crate::say_password_reports(hops.password_reports());
        session
    } else {
        let hop = provider.hop(target, &prepared.host);
        match connect_exec(
            &prepared.host,
            hop.passwords,
            hop.host_key,
            hop.kbdint,
            ConnectOptions {
                passphrases: hop.passphrases,
                legacy_algorithms: provider.legacy_algorithms(target, &prepared.host),
                max_auth_attempts: provider.max_auth_attempts(),
                missing_identity_is_fatal: args.identity_file.is_some(),
                ..Default::default()
            },
        ) {
            Ok(session) => session,
            Err(error) => {
                let (code, detail) = connect_fault(&error);
                return SshResult::fault(
                    format!("✗ {detail}\n"),
                    crate::cmd_exec::own_code(style, code),
                );
            }
        }
    };
    match session.run_bytes(&command, &input) {
        Ok(output) => {
            if let Err(error) = seams.output.write_all(&output.stdout) {
                return SshResult::fault(
                    format!("✗ the output could not be written: {error}\n"),
                    crate::cmd_exec::own_code(style, EXIT_CONFIG),
                );
            }
            if let Some(record) = seams.record.as_mut() {
                let _ = record.write_all(&output.stdout);
            }
            SshResult {
                code: u8::try_from(output.status).unwrap_or(255),
                message: String::new(),
            }
        }
        Err(error) => SshResult::fault(
            format!("✗ the command could not be run: {error}\n"),
            crate::cmd_exec::own_code(style, EXIT_CONNECT),
        ),
    }
}

/// Which side ended the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The **remote** closed the channel — the program on the host finished —
    /// or the output could not be written here. Either way the local terminal
    /// is still open, and the person may type into nothing.
    Remote,
    /// The **input** ended: a **terminal** was closed, and there is nothing
    /// left to type. An input that is **no** terminal does not end the session:
    /// it only ends what the remote can read, and the session waits for the
    /// remote's own end.
    Input,
}

/// The exit code of a session that **fell over** — OpenSSH's own.
///
/// A driver that panicked, or a link that failed mid-session, is not the
/// remote program's status and not a success: `ssh` answers **255** for a
/// transport fault, and `emt ssh --headless HOST < script` is a drop-in
/// for `ssh` in Git and CI, where a mid-run failure that reads as `0` is a
/// command the caller builds on without knowing it never finished.
const EXIT_SESSION_FAULT: u8 = 255;

/// The session's loop: the input goes out, the output comes in, and the
/// terminal's changes are sent as they happen.
///
/// The loop ends when the **remote closes** the channel, and — when the input
/// is a **terminal** — when that terminal goes.
///
/// ## The two ends are not the same end, and the difference is a defect
///
/// The **input** is read on a thread of its own and a blocking read on a
/// **terminal** returns only when the person types. So when the remote ends first
/// — a shell that logged out, a command whose output is complete — that thread is
/// parked in a read that nothing at this end can interrupt, and **waiting for it
/// is waiting for ever**. That was the defect: `emt ssh -t … host -- 'echo
/// DONE'` printed `DONE` and then hung until it was killed, while OpenSSH exited
/// at once.
///
/// The reader is therefore told to **stop** and only the input-ended case
/// waits for it: there the reader has already returned, so joining is free and
/// an in-process caller is left with no thread behind. A remote-ended session
/// leaves the reader to end with the process — and the process is on its way
/// out. **No timer takes part in this**: a shell that is still running must
/// not be closed, and the control test
/// `a_session_whose_program_is_still_running_is_not_closed` says so.
///
/// ## The other half of the same mistake
///
/// The **end of the input** was treated as the end of the session even when it
/// was no terminal at all — a pipe, a file, `/dev/null`. Over
/// `ci/latency-proxy.py` (an 80 ms round trip) `emt ssh --headless HOST`
/// therefore printed an empty screen and exited 0 while Git's own `ssh`, over
/// the same relay, printed the host's greeting: the bytes had simply not
/// arrived yet when this program gave up. A pipe that ends is **not** a
/// terminal that is gone. What OpenSSH does with a pipe is what this does now:
/// send the channel's `eof` — the remote's program sees the end of its input —
/// and then **wait** for the remote's own end, its output and its status.
///
/// So the two answers are:
///
/// * the input ended and it **was** a terminal → the session ends (`End::Input`);
/// * the input ended and it **was not** → the end-of-file goes out once and the
///   loop goes on, until the remote closes.
///
/// ## The exit code: the remote's status, or the fault's 255
///
/// A **clean end** answers the status the remote reported (and `0` when it
/// reported none, as OpenSSH does). A **fault** — the driver panicked
/// ([`SyncSession::fault`]) or a read, a write or the end-of-file failed on
/// the link — answers [`EXIT_SESSION_FAULT`], never the `0` of a session
/// that ended cleanly.
fn pump(session: &mut SyncSession, seams: &mut Seams) -> SshResult {
    let chunk = 4096usize;
    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    let terminal = seams.input.is_terminal();
    let mut input = std::mem::replace(&mut seams.input, Box::new(EmptyInput));
    // The reader's own stop signal. Checked **before** every read, so a reader
    // whose terminal is already quiet ends without needing a keystroke, and
    // after a read returns, so the bytes of a session that has ended are not
    // handed to it.
    let stopping = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = Arc::clone(&stopping);
    let worker = std::thread::Builder::new()
        .name("emuterra-ssh-input".into())
        .spawn(move || {
            use std::sync::atomic::Ordering;
            let mut block = vec![0u8; chunk];
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match input.read(&mut block) {
                    Ok(0) => break,
                    Ok(n) => {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        if sender.send(block[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });

    let mut buffer = vec![0u8; chunk];
    // Whether the **link** failed mid-session: a read, a write or the
    // end-of-file that errored is a transport fault, and the exit code says
    // so (255) rather than defaulting to the remote's missing status.
    let mut transport_fault = false;
    // Whether the **end of a pipe's input** has already been told to the
    // remote. It is told once: after it the reader is gone, and every later
    // round of the loop would answer the same `Disconnected`.
    let mut eof_sent = false;
    let end = loop {
        // The **output**: what the remote said.
        match session.read(&mut buffer) {
            Ok(0) => break End::Remote,
            Ok(n) => {
                let bytes = &buffer[..n];
                if seams.output.write_all(bytes).is_err() {
                    break End::Remote;
                }
                let _ = seams.output.flush();
                if let Some(record) = seams.record.as_mut() {
                    let _ = record.write_all(bytes);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => {
                transport_fault = true;
                break End::Remote;
            }
        }

        // The **input**: what the person typed.
        match receiver.try_recv() {
            Ok(bytes) => {
                if session.write(&bytes).is_err() {
                    transport_fault = true;
                    break End::Remote;
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                // A terminal that ends is a terminal that is gone: the session
                // ends with it.
                if terminal {
                    let _ = session.write(&[0x04]);
                    break End::Input;
                }
                // A **pipe** that ends is not gone, it is only empty: the
                // remote's program sees the end of its input, and the output it
                // still has — and the status it still owes — are the reason the
                // session stays open until **it** says it is over.
                if !eof_sent {
                    eof_sent = true;
                    if session.send_eof().is_err() {
                        transport_fault = true;
                        break End::Remote;
                    }
                }
            }
        }

        // The **resize**: the terminal's new size goes to the remote as a
        // `window-change`, and the mutation "never send it" is what the test
        // of the resize catches.
        if let Some((cols, rows)) = seams.screen.changed() {
            let _ = session.resize(emuterra_core::SshWindowSize::new(
                u32::from(cols),
                u32::from(rows),
            ));
        }

        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    stopping.store(true, std::sync::atomic::Ordering::Relaxed);
    // Only the input's own end lets this join return: see the doc comment. The
    // remote's end leaves the reader to its blocking read, and the process
    // ends it.
    if end == End::Input {
        if let Ok(handle) = worker {
            let _ = handle.join();
        }
    }
    // The **status**: what the remote's program ended with, when it said one
    // — and the **fault** before it. A driver that panicked or a link that
    // failed mid-session is OpenSSH's 255, never the `0` of a clean end; a
    // clean end keeps the remote's own status (and `0` when none was
    // reported, as OpenSSH does).
    let code = if session.fault().is_some() || transport_fault {
        EXIT_SESSION_FAULT
    } else {
        match end {
            End::Remote => u8::try_from(session.exit_status().unwrap_or(0)).unwrap_or(255),
            End::Input => 0,
        }
    };
    SshResult {
        code,
        message: String::new(),
    }
}

/// The directives the flags contribute to the resolver's command-line layer.
fn command_line(args: &SshArgs) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::with_capacity(args.options.len() + 2);
    if let Some(identity) = &args.identity_file {
        pairs.push((
            "IdentityFile".to_string(),
            identity.to_string_lossy().into_owned(),
        ));
    }
    if let Some(jump) = &args.jump_host {
        pairs.push(("ProxyJump".to_string(), jump.clone()));
    }
    pairs.extend(args.options.iter().cloned());
    pairs
}

/// Where the session opens: the flag, or the setting's word.
///
/// The three words of `cli.ssh_default` are the three answers: `headless` is
/// this program, `gui` is the window, and `auto` is **by asking** — the
/// window when one is running, and this program when none is.
fn launch_of(args: &SshArgs, settings: &emuterra_session::Settings) -> Launch {
    match args.launch {
        Launch::Headless => Launch::Headless,
        Launch::Gui => Launch::Gui,
        // The **auto** of the command line is the **setting's** word: the
        // setting decides, and this is only the flag's own "not named".
        Launch::Setting | Launch::Auto => match settings.str_or_default("cli.ssh_default") {
            "gui" => Launch::Gui,
            "auto" => Launch::Auto,
            _ => Launch::Headless,
        },
    }
}

/// Whether the session opens in the **window**.
///
/// The one decision, asked in one place:
///
/// * `--gui` — always the window;
/// * `cli.ssh_default = "gui"` — always the window;
/// * `cli.ssh_default = "auto"` — the window **when one is running**, and this
///   program when none is. The question is asked of the **socket**: a window
///   that answers is a window that runs.
///
/// The answer is asked **before** anything else happens, because the window's
/// path asks for **no** credential: the window asks the person itself, in its
/// own panel.
fn the_window_path(ctx: &Ctx, args: &SshArgs, settings: &emuterra_session::Settings) -> bool {
    match launch_of(args, settings) {
        Launch::Gui => true,
        Launch::Auto => crate::cmd_ipc::a_window_runs(ctx),
        _ => false,
    }
}

/// The **`--gui`** path: the session opens in the running window.
///
/// The window is asked over the IPC socket, and this command asks for **no**
/// credential: the window asks the person itself, in its own masked panel.
///
/// The command does **not** start a window — `emt open` does that (with
/// `cli.open_spawns`) — so a window that is not running is exit `9` and a
/// sentence that says so.
fn open_in_the_window(ctx: &Ctx, args: &SshArgs, style: &crate::cmd_exec::ExitStyle) -> SshResult {
    let open = crate::cmd_ipc::OpenArgs {
        hosts: vec![args.host.clone()],
        // The window is what the person is looking at: the new tab takes the
        // focus.
        focus: true,
        ..crate::cmd_ipc::OpenArgs::default()
    };
    let output = crate::cmd_ipc::open_in_the_running_window(ctx, &open);
    if !output.stdout.is_empty() {
        print!("{}", output.stdout);
    }
    let code = if output.code == crate::EXIT_OK {
        output.code
    } else {
        crate::cmd_exec::own_code(style, output.code)
    };
    SshResult {
        code,
        message: output.stderr,
    }
}

/// The fault of a connect, as the code and the sentence.
fn connect_fault(error: &ConnectError) -> (u8, String) {
    match error {
        ConnectError::IdentityMissing(path) => (
            EXIT_CONFIG,
            format!("the identity file {} does not exist", path.display()),
        ),
        ConnectError::Auth { detail } => (
            crate::EXIT_AUTH,
            format!("the authentication failed: {detail}"),
        ),
        // A changed key is not "not accepted": the detail is the loud warning
        // (`HOST KEY CHANGED … this can be an attack`) and stands alone.
        ConnectError::HostKey {
            reason: emuterra_core::HostKeyRejection::Changed,
            detail: Some(detail),
        } => (EXIT_CONFIG, detail.clone()),
        ConnectError::HostKey { detail, .. } => (
            EXIT_CONFIG,
            match detail {
                Some(detail) => format!("the host key was not accepted: {detail}"),
                None => "the host key was not accepted".to_string(),
            },
        ),
        other => (EXIT_CONNECT, other.to_string()),
    }
}

/// The **parts of one host** — the CLI's own provider.
///
/// The trust decision, the password source and the passphrase source are made
/// **together**, and the **terminal** is where the questions are asked.
struct CliProvider {
    store: Arc<dyn SecretStore>,
    decider: Arc<dyn HostKeyDecider>,
    cache: Arc<SessionCache>,
    policy: emuterra_core::password::PasswordPolicy,
    kbdint: KbdIntOptions,
    password_input: Arc<Mutex<Box<dyn Read + Send>>>,
    password_input_is_terminal: bool,
    notes: Arc<Mutex<dyn FnMut(String) + Send>>,
    store_known_hosts: bool,
    /// Who is offered the legacy algorithms.
    legacy: emuterra_core::connect::LegacyRule,
    max_auth_attempts: u8,
    /// `ssh.connect_timeout_ms`, or the global `--timeout`.
    connect_timeout: std::time::Duration,
    /// `-i` was given: only then is a missing identity file fatal (ssh_config(5)).
    identity_is_explicit: bool,
}

impl CliProvider {
    fn new(
        seams: &Seams,
        settings: &emuterra_session::Settings,
        bookmarks: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            store: Arc::clone(&seams.store),
            decider: Arc::clone(&seams.decider),
            cache: Arc::new(SessionCache::new(std::time::Duration::from_secs(
                settings
                    .num_or_default("ssh.password_cache_idle_s")
                    .max(0.0) as u64,
            ))),
            policy: emuterra_core::password::policy_from_settings(settings),
            kbdint: KbdIntOptions {
                limits: emuterra_core::kbdint::limits_from_settings(settings),
                reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
            },
            password_input: Arc::clone(&seams.password_input),
            password_input_is_terminal: seams.password_input_is_terminal,
            notes: Arc::clone(&seams.notes),
            store_known_hosts: settings.bool_or_default("ssh.store_known_hosts"),
            legacy: emuterra_core::connect::LegacyRule::from_settings(settings, bookmarks),
            max_auth_attempts: emuterra_core::connect::max_auth_attempts_from_settings(settings),
            connect_timeout: emuterra_core::connect::connect_timeout_from_settings(settings),
            identity_is_explicit: false,
        }
    }

    /// The global `--timeout` (milliseconds) replaces the setting.
    fn with_timeout_override(mut self, timeout_ms: Option<u64>) -> Self {
        if let Some(milliseconds) = timeout_ms {
            self.connect_timeout = emuterra_core::connect::flag_timeout(milliseconds);
        }
        self
    }

    fn with_explicit_identity(mut self, explicit: bool) -> Self {
        self.identity_is_explicit = explicit;
        self
    }
}

/// A reader that takes the **shared** reader's lock for the length of a read.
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

impl TargetProvider for CliProvider {
    fn legacy_algorithms(&self, target: &ConnectTarget, _resolved: &ResolvedHost) -> bool {
        self.legacy.allows(&target.name)
    }

    fn missing_identity_is_fatal(&self) -> bool {
        self.identity_is_explicit
    }

    fn max_auth_attempts(&self) -> u8 {
        self.max_auth_attempts
    }

    fn connect_timeout(&self) -> std::time::Duration {
        self.connect_timeout
    }

    fn hop(&self, _target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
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
                inner: Arc::clone(&self.password_input),
            }),
            self.password_input_is_terminal,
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
                    inner: Arc::clone(&self.password_input),
                }),
                self.password_input_is_terminal,
                false,
            )),
            self.kbdint,
            // The terminal draws no box, so `remember` is the policy's default.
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
                    inner: Arc::clone(&self.password_input),
                }),
                self.password_input_is_terminal,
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

/// The program's own **standard input**.
pub struct StdinInput {
    terminal: bool,
}

impl Input for StdinInput {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut handle = std::io::stdin().lock();
        handle.read(buf)
    }

    fn is_terminal(&self) -> bool {
        self.terminal
    }
}

/// The terminal's size and the **changes** of it.
pub struct LocalScreen {
    watch: Option<emuterra_ptyx::terminal::ResizeWatch>,
}

impl LocalScreen {
    /// The watch with the settings' own poll — `cli.resize_poll_ms`, the
    /// schema's `50..=5000` (this screen is the key's reader,
    /// and the number reaches the watch, so a person who sets 50
    /// gets a resize watch every fifty milliseconds and not every two
    /// hundred and fifty).
    fn from_settings(settings: &emuterra_session::Settings) -> Self {
        Self::with_poll(resize_poll(settings))
    }

    fn with_poll(poll: std::time::Duration) -> Self {
        Self {
            watch: emuterra_ptyx::terminal::ResizeWatch::with_poll(poll).ok(),
        }
    }
}

/// The poll `cli.resize_poll_ms` asks for, clamped to the schema's own range.
pub(crate) fn resize_poll(settings: &emuterra_session::Settings) -> std::time::Duration {
    let spec = emuterra_session::defaults::spec_for("cli.resize_poll_ms");
    let raw = settings.int_or_default("cli.resize_poll_ms");
    let lo = spec.and_then(|s| s.min).unwrap_or(50.0) as i64;
    let hi = spec.and_then(|s| s.max).unwrap_or(5_000.0) as i64;
    std::time::Duration::from_millis(raw.clamp(lo, hi).max(1) as u64)
}

impl Screen for LocalScreen {
    fn size(&mut self) -> Option<(u16, u16)> {
        match &self.watch {
            Some(watch) => watch.size(),
            None => emuterra_ptyx::terminal::terminal_size(),
        }
    }

    fn changed(&mut self) -> Option<(u16, u16)> {
        self.watch.as_mut()?.changed()
    }
}

/// An input that is **over** — the placeholder the loop leaves behind.
struct EmptyInput;

impl Input for EmptyInput {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ctx;

    /// `cli.resize_poll_ms` has a reader: the number
    /// reaches the CLI's resize watch, and the schema's own range clamps it.
    #[test]
    fn the_resize_poll_is_the_settings_own_number() {
        let d = resize_poll(&emuterra_session::Settings::default());
        assert_eq!(
            d,
            std::time::Duration::from_millis(250),
            "the default is the schema's own 250 ms",
        );
        let mut s = emuterra_session::Settings::default();
        s.set("cli.resize_poll_ms", "150")
            .expect("150 is inside the schema's range");
        assert_eq!(
            resize_poll(&s),
            std::time::Duration::from_millis(150),
            "a chosen poll was not the number the watch was given",
        );
        // A number outside the schema's range still must not reach the
        // watch.
        let mut s = emuterra_session::Settings::default();
        s.set("cli.resize_poll_ms", "900000")
            .expect("the value is an integer");
        assert_eq!(
            resize_poll(&s),
            std::time::Duration::from_millis(5_000),
            "the ceiling is the schema's own 5000, not a literal",
        );
        s.set("cli.resize_poll_ms", "1").expect("an integer");
        assert_eq!(
            resize_poll(&s),
            std::time::Duration::from_millis(50),
            "the floor is the schema's own 50",
        );
        let spec = emuterra_session::defaults::spec_for("cli.resize_poll_ms").expect("in schema");
        assert_eq!((spec.min, spec.max), (Some(50.0), Some(5000.0)));
    }

    fn parsed(words: &[&str]) -> SshArgs {
        let args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        match parse_args(&Ctx::default(), &args).expect("the args parse") {
            Parsed::Args(args) => *args,
            Parsed::Help => panic!("a help was asked for, and this test wants the args"),
        }
    }

    /// The **shipped** path, not the shared parser on its own: `parse_args`
    /// looks at its own flags first, and it claimed every short flag for
    /// itself and refused the documented ones.
    #[test]
    fn the_documented_short_flags_reach_the_shared_parser() {
        let args = parsed(&[
            "-p",
            "2222",
            "-l",
            "tester",
            "-i",
            "/tmp/key",
            "-F",
            "/tmp/config",
            "-o",
            "Port=2222",
            "-J",
            "bastion",
            "fixture",
        ]);
        assert_eq!(args.host, "fixture");
        assert_eq!(args.port, Some(2222));
        assert_eq!(args.user.as_deref(), Some("tester"));
        assert_eq!(
            args.identity_file.as_deref(),
            Some(std::path::Path::new("/tmp/key"))
        );
        assert_eq!(
            args.config_file.as_deref(),
            Some(std::path::Path::new("/tmp/config"))
        );
        assert_eq!(args.jump_host.as_deref(), Some("bastion"));
        assert_eq!(args.options.len(), 1);
    }

    #[test]
    fn the_sessions_own_short_flags_are_still_read_here() {
        let args = parsed(&["-tt", "fixture"]);
        assert_eq!(args.pty, Pty::Force);
        assert_eq!(args.host, "fixture");
        let args = parsed(&["-T", "fixture"]);
        assert_eq!(args.pty, Pty::Never);
        let args = parsed(&["-N", "fixture"]);
        assert!(args.no_shell);
    }

    /// The seams of a **pump** test — no terminal, no store, no world.
    fn pump_seams() -> Seams {
        struct QuietScreen;
        impl Screen for QuietScreen {
            fn size(&mut self) -> Option<(u16, u16)> {
                Some((80, 24))
            }
            fn changed(&mut self) -> Option<(u16, u16)> {
                None
            }
        }
        Seams {
            store: Arc::new(emuterra_secrets::MemoryStore::new()),
            decider: Arc::new(emuterra_core::host_key::NoDecider),
            password_input: Arc::new(Mutex::new(Box::new(std::io::empty()))),
            password_input_is_terminal: false,
            notes: Arc::new(Mutex::new(|_line: String| {})),
            input: Box::new(EmptyInput),
            screen: Box::new(QuietScreen),
            output: Box::new(std::io::sink()),
            record: None,
        }
    }

    /// A driver that **panicked** exits **255** — OpenSSH's own code for a
    /// session that fell over — and not the `0` of a session that ended
    /// cleanly. `emt ssh --headless HOST < script` is a drop-in for
    /// `ssh` in Git and CI, and a mid-run fault that reads as success is a
    /// defect of the worst kind: the caller builds on a command that never
    /// ran.
    #[test]
    fn a_panicking_driver_exits_255() {
        let mut session = SyncSession::panicking_driver("the driver fell over");
        let result = pump(&mut session, &mut pump_seams());
        assert_eq!(
            result.code, 255,
            "a fault is not a success: {}",
            result.message
        );
        // The driver's panic is caught on **its own thread**, and the reason
        // travels to the session through the inbox — so it may not be there
        // when the pump ends. The session's read does not block, so the test
        // asks again until the reason arrives (a second, short wait) instead
        // of reading the machine's timing as a defect.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while session.fault().is_none() && std::time::Instant::now() < deadline {
            let mut byte = [0u8; 1];
            let _ = session.read(&mut byte);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            session.fault().is_some(),
            "the fault is the driver's own panic"
        );
    }
}
