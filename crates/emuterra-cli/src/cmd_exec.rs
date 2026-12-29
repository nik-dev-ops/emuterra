//! `emt exec` — run a command on a host and print what it printed.
//!
//! ## What it is
//!
//! The **non-interactive** half of an SSH client:
//!
//! ```text
//! emt exec [flags] HOST [-- CMD…]
//! ```
//!
//! The standard input goes to the command, the command's output comes back on
//! **stdout** and its error output on **stderr**, and the **exit code is the
//! remote's** — the way OpenSSH's `ssh host command` behaves.
//!
//! ## The exit codes
//!
//! | Code | Meaning |
//! |---|---|
//! | the remote's | the command's own status — `0`, `1`, `2`, … |
//! | 2 | a usage fault — a flag this build does not have, a directive this build does not honour |
//! | 3 | the **credentials** were refused |
//! | 4 | the connection was not established |
//! | 5 | there is no such host |
//! | 8 | the configuration is broken |
//!
//! The two sets **collide** — a remote `exit 3` looks like "the credentials
//! were refused" — and `cli.exit_codes = legacy` is the answer for a script
//! written against `ssh`: every **own** failure is then **255**, OpenSSH's own
//! convention, and the remote's status is still the remote's.
//!
//! ## The bytes
//!
//! The two streams are **bytes**, not text: a command that prints a binary
//! file comes back byte for byte. That is why this command does not use the
//! CLI's `Output` (which is `String`s) and has its own.
//!
//! ## The trust decision
//!
//! The host key is asked **on the terminal** ([`crate::host_key_tty`]), and a
//! host key with **no answer** is refused: a program that answered "yes" on
//! its own behalf would trust a key nobody compared.
//!
//! ## The forwards
//!
//! `-L`, `-R` and `-D` are OpenSSH's and they **run the forward for the life
//! of the command**; the config's own `LocalForward`, `RemoteForward` and
//! `DynamicForward` run beside them. `-N` is `emt ssh`'s flag and is
//! refused here: `exec` runs a command and ends.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use emuterra_core::chain::Hop;
use emuterra_core::connect::ConnectOptions;
use emuterra_core::host_key::{HostKeyDecider, KnownHostsVerifier};
use emuterra_core::kbdint::{KbdIntOptions, KbdIntSource};
use emuterra_core::passphrase::KeyringPassphraseSource;
use emuterra_core::password::{KeyringPasswordSource, PasswordAsker, SessionCache};
use emuterra_core::target::{
    prepare_target, ConfigForwards, ConfigTargetResolver, ConnectTarget, TargetProvider,
};
use emuterra_core::{connect_exec, AddKeysPolicy, ConnectError};
use emuterra_secrets::SecretStore;
use emuterra_sshconf::ResolvedHost;

use crate::host_key_tty::TtyDecider;
use crate::{Ctx, EXIT_AUTH, EXIT_CONFIG, EXIT_CONNECT, EXIT_NOT_FOUND, EXIT_USAGE};

/// The arguments of `emt exec`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecArgs {
    /// The host — an alias of the ssh config, or an address.
    pub host: String,
    /// The command to run.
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
    ///
    /// They run for the life of the command: the command's own connection is
    /// one, and the forward's is another.
    pub forwards: Vec<crate::ssh_args::ForwardFlag>,
    /// `--expose`: the person's answer to "this bind is outside the loopback".
    pub expose: bool,
}

/// What the command produced.
///
/// The two streams are **bytes** — a command that prints a binary file comes
/// back byte for byte — and the code is the **remote's** status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecResult {
    /// What goes to stdout.
    pub stdout: Vec<u8>,
    /// What goes to stderr.
    pub stderr: Vec<u8>,
    /// The exit code.
    pub code: u8,
}

impl ExecResult {
    /// A fault: a message on stderr and a code.
    fn fault(message: impl Into<String>, code: u8) -> Self {
        Self {
            stdout: Vec::new(),
            stderr: message.into().into_bytes(),
            code,
        }
    }

    /// Writes the two streams where they belong and returns the code.
    pub fn print(&self) -> u8 {
        if !self.stdout.is_empty() {
            let mut out = std::io::stdout();
            let _ = out.write_all(&self.stdout);
            let _ = out.flush();
        }
        if !self.stderr.is_empty() {
            let mut err = std::io::stderr();
            let _ = err.write_all(&self.stderr);
            let _ = err.flush();
        }
        self.code
    }
}

/// The seams of the command — the parts a test has to choose.
///
/// The store is a seam because the product's store is the OS keyring, and a
/// test that wrote a secret into it would be a test that changes the world.
/// The reader and the "is this a terminal" are the same pair the password's
/// reader takes, for the same reason: a test cannot arrange the real standard
/// input.
pub struct Seams<'a> {
    /// The credential store.
    pub store: Arc<dyn SecretStore>,
    /// Where the command's input comes from.
    pub input: &'a mut dyn Read,
    /// Whether that place is a terminal — a terminal's input is **not** read.
    pub stdin_is_terminal: bool,
    /// The trust decision.
    pub decider: Arc<dyn HostKeyDecider>,
}

/// The usage of `emt exec` — what `--help` prints.
///
/// The flags are **OpenSSH's**, and the long forms are this program's own:
/// `cli.ssh_compat = false` turns the short ones off.
pub fn usage() -> String {
    let mut text = String::new();
    text.push_str("emt exec [flags] HOST [-- CMD…]\n\n");
    text.push_str("  runs a command on a host and prints what it printed\n");
    text.push_str("  the exit code is the remote's own status\n\n");
    text.push_str("the flags:\n");
    text.push_str("  -p, --port PORT        the port (the config's Port is used without it)\n");
    text.push_str("  -l, --user USER        the user\n");
    text.push_str("  -i, --identity-file F  the private key to offer\n");
    text.push_str("  -F, --config FILE      the ssh config to read\n");
    text.push_str("  -J, --jump-host HOP    the jump host\n");
    text.push_str("  -o, --option K=V       one directive, as in the config\n");
    text.push_str("  -L [bind:]port:host:port   forward a local port to the host\n");
    text.push_str("  -R [bind:]port:host:port   ask the host to forward a port\n");
    text.push_str("  -D [bind:]port              a SOCKS5 proxy on this machine\n");
    text.push_str("      --expose            confirm a bind outside the loopback\n");
    text.push('\n');
    text.push_str("the short flags are off when `cli.ssh_compat` is false\n");
    text.push_str(
        "a forward runs for the life of the command, and the config's own forwards run beside it\n",
    );
    text
}

/// What the flags of `emt exec` said.
pub enum Parsed {
    /// The person asked for the **help**.
    Help,
    /// The arguments of the command.
    ///
    /// **Boxed** because the other variant is empty and this one is over two
    /// hundred bytes on the Windows target: a `large_enum_variant` that only
    /// the Windows build sees (the same shape as `cmd_ssh`'s).
    Args(Box<ExecArgs>),
}

/// Reads the flags of `emt exec` and answers the code of a refusal.
///
/// The `compat` fact is the settings' own (`cli.ssh_compat`), and the short
/// flags are off when it is false — the flag is **refused** and not ignored,
/// because a flag that is silently ignored is a flag the person believes is
/// in force.
pub fn parse_args(ctx: &Ctx, args: &[String]) -> Result<Parsed, u8> {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let style = exit_style(&settings);
    let compat = settings.bool_or_default("cli.ssh_compat");
    match crate::ssh_args::parse(args, compat) {
        Ok(parsed) => {
            if parsed.help {
                return Ok(Parsed::Help);
            }
            Ok(Parsed::Args(Box::new(ExecArgs {
                host: parsed.host,
                command: parsed.command,
                port: parsed.port,
                user: parsed.user,
                identity_file: parsed.identity_file,
                config_file: parsed.config_file,
                jump_host: parsed.jump_host,
                options: parsed.options,
                forwards: parsed.forwards,
                expose: parsed.expose,
            })))
        }
        Err(refusal) => {
            eprintln!("✗ {}", refusal.sentence());
            Err(own_code(&style, EXIT_USAGE))
        }
    }
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, args: &ExecArgs) -> u8 {
    let store =
        crate::store::selected(ctx, Arc::new(crate::store::TtyUnlocker::from_stdin())).store;
    let mut input = std::io::stdin();
    let mut seams = Seams {
        store,
        input: &mut input,
        stdin_is_terminal: crate::store::stdin_is_a_terminal(),
        decider: {
            let settings = ctx.settings_lenient().unwrap_or_default();
            Arc::new(
                TtyDecider::from_stdin()
                    .with_policy(crate::host_key_tty::changed_key_policy(&settings))
                    .with_opt_in_hosts(crate::host_key_tty::changed_key_opt_in_hosts(&settings)),
            )
        },
    };
    output_with(ctx, args, &mut seams).print()
}

/// Runs the command and hands back what it produced — the shape a test reads.
pub fn output_with(ctx: &Ctx, args: &ExecArgs, seams: &mut Seams<'_>) -> ExecResult {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(error) => {
            // The style is the settings' own, and the settings are what could
            // not be read — so the code is the **standard** one.
            return ExecResult::fault(format!("✗ {error}\n"), EXIT_CONFIG);
        }
    };
    let style = exit_style(&settings);

    // **The command is required**: an interactive session is `emt
    // ssh`, and a command that runs nothing is a command that does not
    // exist.
    if args.command.is_empty() {
        return ExecResult::fault(
            "✗ `exec` needs a command\n  emt exec HOST -- CMD…\n  \
             an interactive session is `emt ssh`\n",
            own_code(&style, EXIT_USAGE),
        );
    }

    // The **configuration file**: `-F` names one, and the whole resolution is
    // read from it. Without it, the flag the person gave is read from the
    // file the person has.
    let config_path = match args
        .config_file
        .clone()
        .map(Ok)
        .unwrap_or_else(|| crate::resolve_ssh_config(ctx.ssh_config.as_deref()))
    {
        Ok(path) => path,
        Err(message) => {
            return ExecResult::fault(format!("✗ {message}\n"), own_code(&style, EXIT_CONFIG))
        }
    };

    if !crate::cmd_transfer::host_is_known(&config_path, ctx.bookmarks_path.as_deref(), &args.host)
    {
        return ExecResult::fault(
            format!(
                "✗ there is no host named {}\n  the hosts are the ones in {}\n",
                args.host,
                config_path.display()
            ),
            own_code(&style, EXIT_NOT_FOUND),
        );
    }

    // The **target**: the name, the overrides and the command-line directives.
    let target = ConnectTarget {
        name: args.host.clone(),
        port: args.port,
        user: args.user.clone(),
        policy: None,
        command_line: command_line(args),
    };

    // The **rules** — the resolution, the refusal of a directive this build
    // does not honour and the validation of the chain — are the core's
    // one function, so the window and this command refuse the same hosts.
    let resolver =
        ConfigTargetResolver::new(&config_path).with_saved_hosts(ctx.bookmarks_path.clone());
    let depth = crate::jump_max_depth(ctx).unwrap_or(5);
    let prepared = match prepare_target(&target, &resolver, depth, ConfigForwards::Start) {
        Ok(prepared) => prepared,
        Err(error) => {
            let code = match error {
                emuterra_core::TargetError::Unsupported { .. } => EXIT_USAGE,
                emuterra_core::TargetError::ForwardsNotStarted { .. } => EXIT_USAGE,
                emuterra_core::TargetError::Chain(_) => EXIT_USAGE,
                emuterra_core::TargetError::Connect(_) => EXIT_CONNECT,
            };
            return ExecResult::fault(format!("✗ {error}\n"), own_code(&style, code));
        }
    };

    let cache = Arc::new(SessionCache::new(std::time::Duration::from_secs(
        settings
            .num_or_default("ssh.password_cache_idle_s")
            .max(0.0) as u64,
    )));

    // The **provider**: the pieces of a connect to **one** host — the target
    // or a hop of the chain. Every hop has its **own** verifier, its own
    // password source and its own keyboard-interactive, and the provider is
    // what builds them.
    let provider = Arc::new(ExecProvider {
        store: Arc::clone(&seams.store),
        decider: Arc::clone(&seams.decider),
        cache: Arc::clone(&cache),
        policy: emuterra_core::password::policy_from_settings(&settings),
        kbdint: emuterra_core::kbdint::KbdIntOptions {
            limits: emuterra_core::kbdint::limits_from_settings(&settings),
            reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
        },
        store_known_hosts: settings.bool_or_default("ssh.store_known_hosts"),
        connect_timeout: emuterra_core::connect::connect_timeout(&settings, ctx.timeout),
        max_auth_attempts: emuterra_core::connect::max_auth_attempts_from_settings(&settings),
        legacy: emuterra_core::connect::LegacyRule::from_settings(
            &settings,
            ctx.bookmarks_path.clone(),
        ),
        identity_is_explicit: args.identity_file.is_some(),
        stdin_is_terminal: crate::store::stdin_is_a_terminal(),
        asker_sink: Arc::new(Mutex::new({
            let stderr = std::io::stderr();
            move |line: String| {
                let mut stderr = stderr.lock();
                let _ = writeln!(stderr, "{line}");
            }
        })),
    });

    // The **connect**: a command's session — an `exec` request and no shell.
    //
    // Through a **jump host** the chain is opened by the core's own function
    // (`connect_chain_run`): every hop is a full connection with its own
    // trust decision and its own password, and the target's connection is
    // what the command's channel is opened on.
    let (mut session, reports) = if prepared.chain.len() > 1 {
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
                return ExecResult::fault(format!("✗ {detail}\n"), own_code(&style, code));
            }
        };
        (session, hops.password_reports())
    } else {
        let mut hop = provider.hop(&target, &prepared.host);
        let outcome = hop.outcome.take();
        let session = match connect_exec(
            &prepared.host,
            hop.passwords,
            hop.host_key,
            hop.kbdint,
            ConnectOptions {
                passphrases: hop.passphrases,
                max_auth_attempts: provider.max_auth_attempts(),
                connect_timeout: provider.connect_timeout(),
                legacy_algorithms: provider.legacy_algorithms(&target, &prepared.host),
                // Only an explicit `-i` is an instruction; the config's own is a warning.
                missing_identity_is_fatal: args.identity_file.is_some(),
                ..ConnectOptions::default()
            },
        ) {
            Ok(session) => session,
            Err(error) => {
                if let Some(outcome) = &outcome {
                    outcome.failed();
                }
                let (code, mut detail) = connect_fault(&error);
                if let Some(outcome) = &outcome {
                    detail = outcome.explain_auth(&detail);
                }
                return ExecResult::fault(format!("✗ {detail}\n"), own_code(&style, code));
            }
        };
        let reports = outcome
            .map(|outcome| vec![outcome.connected()])
            .unwrap_or_default();
        (session, reports)
    };
    crate::say_password_reports(reports);
    // The **X11 display** (`ssh.x11_forwarding`): said, not silent.
    crate::say_x11_note(&settings);

    // The **forwards**: the config's directives and the command line's flags.
    // They run for the life of the command — the command's own connection is
    // one, and the forward's is another.
    let forwards = match crate::forwards::collect(&prepared.forwards, &args.forwards) {
        Ok(forwards) => forwards,
        Err(reason) => {
            return ExecResult::fault(format!("✗ {reason}\n"), own_code(&style, EXIT_USAGE))
        }
    };
    let _forwards = if forwards.is_empty() {
        None
    } else {
        // The **provider** of the forwards' connections: the **same** pieces
        // the command's own connection used — the same store, the same trust
        // decision and the same **cache**, so the password is asked once.
        let provider = Arc::new(
            crate::cmd_tunnel::TunnelProvider::new(
                &settings,
                Arc::clone(&seams.store),
                ctx.bookmarks_path.clone(),
            )
            .with_cache(Arc::clone(&cache))
            .with_decider(Arc::clone(&seams.decider))
            .with_timeout_override(ctx.timeout),
        );
        match crate::forwards::start(
            &args.host,
            &forwards,
            resolver,
            provider as Arc<dyn emuterra_core::target::TargetProvider>,
            &settings,
            Arc::clone(&seams.store),
            args.expose,
        ) {
            Ok(running) => Some(running),
            Err(reason) => {
                return ExecResult::fault(format!("✗ {reason}\n"), own_code(&style, EXIT_USAGE))
            }
        }
    };

    // The **input**: the standard input goes to the command. A **terminal** is
    // not read — a person at a terminal is not piping a file into the
    // command, and reading it would wait for ever.
    let chunk = settings.num_or_default("cli.io_chunk_bytes").max(4096.0) as usize;
    let input = if seams.stdin_is_terminal {
        Vec::new()
    } else {
        match read_all(seams.input, chunk) {
            Ok(bytes) => bytes,
            Err(error) => {
                return ExecResult::fault(
                    format!("✗ the input could not be read: {error}\n"),
                    own_code(&style, EXIT_CONFIG),
                )
            }
        }
    };

    // The **command**: the words joined, the way OpenSSH sends them — the
    // server's own shell reads the line.
    let command = args.command.join(" ");
    match session.run_bytes(&command, &input) {
        Ok(output) => ExecResult {
            stdout: output.stdout,
            stderr: output.stderr,
            // The **remote's** status is the exit code, and a status above
            // 255 is 255 — the shell's own answer.
            code: u8::try_from(output.status).unwrap_or(255),
        },
        Err(error) => ExecResult::fault(
            format!("✗ the command could not be run: {error}\n"),
            own_code(&style, EXIT_CONNECT),
        ),
    }
}

/// The directives the flags contribute to the resolver's command-line layer.
///
/// The port and the user are **not** among them: they are the target's own
/// fields, and the core's resolver turns them into `Port` and `User`
/// directives itself — one place, and the first pair of the layer.
fn command_line(args: &ExecArgs) -> Vec<(String, String)> {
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

/// Reads the whole of `input`, in blocks of `chunk` bytes.
///
/// The block size is `cli.io_chunk_bytes` — the program's own I/O block — and
/// it is read **once**: the command's input is what the person piped in, and
/// the program's own answer is not a number of megabytes.
fn read_all(input: &mut dyn Read, chunk: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes: Vec<u8> = Vec::new();
    let mut block = vec![0u8; chunk.max(1)];
    loop {
        let read = input.read(&mut block)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..read]);
    }
    Ok(bytes)
}

/// The set of exit codes this run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExitStyle {
    /// The design's own codes.
    Standard,
    /// OpenSSH's: every own failure is **255**.
    Legacy,
}

/// The style the settings ask for.
///
/// The words are the **schema's** own (`cli.exit_codes` is a list), and a word
/// the schema does not know is the default: `Settings::load` has already
/// recorded the disagreement as a warning.
pub(crate) fn exit_style(settings: &emuterra_session::Settings) -> ExitStyle {
    match settings.str_or_default("cli.exit_codes") {
        "legacy" => ExitStyle::Legacy,
        _ => ExitStyle::Standard,
    }
}

/// The code of an **own** failure, in the style this run uses.
pub(crate) fn own_code(style: &ExitStyle, code: u8) -> u8 {
    match style {
        ExitStyle::Standard => code,
        ExitStyle::Legacy => 255,
    }
}

/// The pieces of a connect to **one** host.
///
/// The target and every **hop** of a chain are built the same way: a verifier
/// for **this** host's key, a password source for **this** host's account, a
/// keyboard-interactive responder and a passphrase source.
///
/// The provider is what makes a chain possible: the chain asks it for a hop
/// and it answers with a hop's own pieces — never with the target's.
struct ExecProvider {
    store: Arc<dyn SecretStore>,
    decider: Arc<dyn HostKeyDecider>,
    cache: Arc<SessionCache>,
    policy: emuterra_core::password::PasswordPolicy,
    kbdint: KbdIntOptions,
    store_known_hosts: bool,
    connect_timeout: std::time::Duration,
    max_auth_attempts: u8,
    legacy: emuterra_core::connect::LegacyRule,
    identity_is_explicit: bool,
    stdin_is_terminal: bool,
    asker_sink: Arc<Mutex<dyn FnMut(String) + Send>>,
}

impl ExecProvider {
    /// The pieces of a connect to `resolved`.
    fn parts(&self, resolved: &ResolvedHost) -> Hop {
        let verifier = Arc::new(KnownHostsVerifier::new(
            resolved,
            self.store_known_hosts,
            Arc::clone(&self.decider),
        ));

        let asker = Arc::new(crate::cmd_key::TerminalAsker::new(
            &resolved.alias,
            Box::new(std::io::stdin()),
            self.stdin_is_terminal,
            false,
            self.policy.remembers_by_default(),
            Arc::clone(&self.asker_sink),
        ));
        let (source, outcome) = KeyringPasswordSource::new(
            Arc::clone(&self.store),
            self.policy,
            Arc::clone(&self.cache),
            Arc::clone(&asker) as Arc<dyn PasswordAsker>,
            // The decider is the terminal's, and it **can** confirm a key —
            // so the fact is asked of the verifier, which is the only thing
            // that knows it.
            {
                let verifier = Arc::clone(&verifier);
                Arc::new(move || verifier.accepted_new_key())
            },
        );

        let kbdint = KbdIntSource::new(
            Arc::clone(&self.store),
            Arc::clone(&self.cache),
            Arc::new(crate::kbdint::TtyKbdInt::from_stdin_with(false)),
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
            Arc::new(crate::passphrase::TtyPassphrase::from_stdin_with(false)),
        );

        Hop {
            host_key: verifier,
            passwords: Box::new(source),
            kbdint: Some(Box::new(kbdint)),
            passphrases: Some(Box::new(passphrases)),
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
            outcome: Some(outcome),
        }
    }
}

impl TargetProvider for ExecProvider {
    fn legacy_algorithms(&self, target: &ConnectTarget, _resolved: &ResolvedHost) -> bool {
        self.legacy.allows(&target.name)
    }

    fn hop(&self, _target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
        self.parts(resolved)
    }

    /// Only an explicit `-i` is an instruction; the config's own is a warning.
    fn missing_identity_is_fatal(&self) -> bool {
        self.identity_is_explicit
    }

    fn max_auth_attempts(&self) -> u8 {
        self.max_auth_attempts
    }

    fn connect_timeout(&self) -> std::time::Duration {
        self.connect_timeout
    }
}

/// The fault of a connect, as the code and the sentence.
///
/// The codes come from the **kind** of the failure and never from the English
/// of a message.
fn connect_fault(error: &ConnectError) -> (u8, String) {
    match error {
        ConnectError::IdentityMissing(path) => (
            EXIT_CONFIG,
            format!("the identity file {} does not exist", path.display()),
        ),
        ConnectError::Auth { detail } => {
            (EXIT_AUTH, format!("the authentication failed: {detail}"))
        }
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
