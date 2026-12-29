//! The **target** of a connect, and the one way to open a session.
//!
//! ## Why this is in the core and not in the window
//!
//! *"`ConnectTarget` moves to `emuterra-core` with a GUI-free `open_target(...)` …
//! `emuterra-ui/src/connect.rs` calls it, so the window and the CLI cannot open a
//! session two ways."*
//!
//! The window had its own connect (`crates/emuterra-ui/src/connect.rs`) and the core
//! had its own (`crates/emuterra-core/src/connect.rs`), and each of them decided
//! three things for itself: how the alias becomes a host, which resolution the trust
//! decision is made against, and whether a host behind a jump host is dialled
//! directly or through the hop.
//!
//! ## The one resolution
//!
//! Resolving twice would be two reads of a file a person can edit between the two
//! reads, and the trust decision would depend on which read happened first.
//!
//! So [`open_target`] resolves **once**, hands that one resolution to the
//! provider that builds the verifier, and connects with it. The seam that makes
//! the claim checkable is [`TargetResolver`]: a test can count the resolutions.
//!
//! ## The overrides go through the **command-line layer**
//!
//! The Connect dialog collects a port and a user, and they **replace** what
//! `~/.ssh/config` says for that alias. So the dialog's port and user are applied
//! **as command-line directives**, and the resolution that comes out already carries
//! them.
//!
//! The alternative — writing them over the resolution afterwards — gives the
//! same two values and a **different** set of facts: the verifier would be
//! built from a resolution whose `port` had been changed behind the resolver's
//! back, and the origin of the port would still point at the config's line.
//! One rule, applied once, is the whole point.
//!
//! ## What is **not** here
//!
//! The window's questions: a panel is a drawing, and the person is asked
//! through the caller's own seams — the [`TargetProvider`] is where the trust
//! decision, the password source and the rest are made.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_sshconf::{
    is_concrete_alias, parse_jump_hop, unsupported_in_command_line, IncludeLoader, ParsedConfig,
    ResolveOpts, ResolvedHost, UnsupportedDirective,
};

use crate::chain::{ChainError, Hop, HopProvider};
use crate::connect::{connect, connect_chain, ConnectError, ConnectOptions, WindowSize};
use crate::password::PasswordPolicy;

/// What to connect to.
///
/// ## Why it is more than a name
///
/// Because the **Connect dialog** takes a port and a user as well as a host,
/// and a connect that dropped them would be a dialog that collects values it
/// does not use. The Quick-connect row sends a target with nothing overridden,
/// which is exactly what it means by a name.
///
/// ## The overrides are **over** the config, not beside it
///
/// A port or a user given here **replaces** what `~/.ssh/config` says for that
/// alias, and an unset one leaves the config's value alone. The other way
/// round — the config overriding the panel — would make the panel's fields
/// dead whenever the alias is in the config, which is most of the time.
///
/// The command-line directives travel with the target, so the resolver gets
/// one complete description of the connect request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTarget {
    /// The alias or the hostname to connect to.
    pub name: String,
    /// The port, when one was given.
    pub port: Option<u16>,
    /// The user, when one was given.
    pub user: Option<String>,
    /// The password policy for **this** connect, when the person chose one.
    pub policy: Option<PasswordPolicy>,
    /// Directives supplied with `-o`, applied before the SSH config file.
    pub command_line: Vec<(String, String)>,
}

impl ConnectTarget {
    /// A target with nothing overridden — what the Quick-connect row sends.
    pub fn named(name: impl Into<String>) -> Self {
        ConnectTarget {
            name: name.into(),
            port: None,
            user: None,
            policy: None,
            command_line: Vec::new(),
        }
    }
}

/// What one resolution produced.
///
/// ## Why the pieces travel together
///
/// Because the chain builder needs the **parsed config** and the **options**,
/// and the target needs the **host** — and the chain must be built from the
/// very resolution the host came from. Three values read from one file, handed
/// over as one value, so no caller can pair the host of one read with the
/// config of another.
pub struct Resolution {
    /// The host, resolved.
    pub host: ResolvedHost,
    /// The parsed config — the chain builder's own input.
    pub parsed: ParsedConfig,
    /// The options a **hop** is resolved with.
    ///
    /// They are **not** the options the target was resolved with: the command
    /// line was given for **this** host, and a hop is a different host on a
    /// different machine. A `-o Port=2222` for the target must not move the
    /// jump host's port.
    pub hop_opts: ResolveOpts,
}

/// The seam that makes "resolved **once**" checkable.
///
/// ## Why a trait and not a function
///
/// Because a claim about a number of resolutions can only be checked with an
/// instrument, and the instrument is a resolver that **counts**. A function
/// that reads the config would be counted by the test that replaced it — which
/// proves nothing.
pub trait TargetResolver: Send + Sync {
    /// Resolves the target — **once**.
    ///
    /// The complete target carries its command-line directives, port and
    /// user. Asking the resolver twice would ask two questions that must have
    /// the same answer.
    fn resolve(&self, target: &ConnectTarget) -> Resolution;
}

/// The resolver that reads the config at a path.
///
/// It is the **product's** resolver: the file is read once, the target's
/// overrides are applied through the command-line layer, and the pieces the
/// chain builder needs are handed over together.
pub struct ConfigTargetResolver {
    ssh_config: PathBuf,
    /// Whether a name is looked up among the saved hosts and split as an
    /// address first; see [`ConfigTargetResolver::with_saved_hosts`].
    names: bool,
    /// The bookmarks file of the saved hosts.
    bookmarks: Option<PathBuf>,
}

impl ConfigTargetResolver {
    /// The resolver for the config at `ssh_config`.
    pub fn new(ssh_config: impl Into<PathBuf>) -> Self {
        Self {
            ssh_config: ssh_config.into(),
            names: false,
            bookmarks: None,
        }
    }

    /// The resolver for **names a person wrote**: a saved host is dialled at its
    /// own address, and `user@host:port` is split into its parts.
    ///
    /// A caller that hands over a target it already read from a bookmark (the
    /// window's session) does not need it. Without it, a name is looked up in the
    /// SSH config alone, and a host that only a bookmark defines would be dialled
    /// as a DNS name.
    pub fn with_saved_hosts(mut self, bookmarks: Option<PathBuf>) -> Self {
        self.names = true;
        self.bookmarks = bookmarks;
        self
    }

    /// The target the name stands for, and the bookmark it came from.
    ///
    /// What the caller gave wins: its directives stay in front of the bookmark's,
    /// and its port and user are applied before both.
    fn named(&self, target: &ConnectTarget) -> (ConnectTarget, Option<Bookmark>) {
        if !self.names {
            return (target.clone(), None);
        }
        let saved = self
            .bookmarks
            .as_deref()
            .and_then(|path| typed_saved_host(&target.name, path));
        let (bookmark, saved) = saved.unzip();
        let found = match saved {
            Some(found) => found,
            None => match target_for(&target.name, &self.ssh_config, None) {
                Ok(choice) => choice.target,
                Err(_) => return (target.clone(), None),
            },
        };
        let mut merged = target.clone();
        merged.name = found.name;
        if let Some(port) = found.port {
            merged
                .command_line
                .push(("Port".to_string(), port.to_string()));
        }
        if let Some(user) = found.user {
            merged.command_line.push(("User".to_string(), user));
        }
        merged.command_line.extend(found.command_line);
        (merged, bookmark)
    }

    /// The config this resolver reads.
    pub fn path(&self) -> &Path {
        &self.ssh_config
    }
}

impl TargetResolver for ConfigTargetResolver {
    fn resolve(&self, target: &ConnectTarget) -> Resolution {
        let (target, bookmark) = self.named(target);
        let (parsed, _) = IncludeLoader::parse(&self.ssh_config);
        let dir = self.ssh_config.parent().unwrap_or(&self.ssh_config);
        let mut opts = ResolveOpts::new(dir);
        // The **hop's** options are the ones **without** the command line, and
        // they are taken before the command line is put on the target's.
        let hop_opts = opts.clone();
        opts.command_line = directives(&target);
        let mut host = emuterra_sshconf::resolve_with(&parsed, &target.name, &opts);
        if let Some(bookmark) = &bookmark {
            mark_bookmark_strict(&mut host, bookmark);
        }
        Resolution {
            host,
            parsed,
            hop_opts,
        }
    }
}

/// The directives a target contributes, and the ones the caller gave.
///
/// ## The order
///
/// The target's **port and user first**: they are the ones a person typed into
/// a field (the Connect dialog) or gave as a flag (`-p`, `-l`), and the
/// command line's `-o Port=…` is the more general spelling of the same thing.
/// The command line is applied before the file, so the first pair here is the
/// one that wins over the file's — which is what "the override replaces the
/// config's value" means.
fn directives(target: &ConnectTarget) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::with_capacity(target.command_line.len() + 2);
    if let Some(port) = target.port {
        pairs.push(("Port".to_string(), port.to_string()));
    }
    if let Some(user) = target.user.as_deref() {
        if !user.is_empty() {
            pairs.push(("User".to_string(), user.to_string()));
        }
    }
    pairs.extend(target.command_line.iter().cloned());
    pairs
}

/// The parts of one host that a connect needs — the seams the caller owns.
///
/// ## Why a provider and not a list of parameters
///
/// A caller that handed the verifier and the password source out separately
/// could hand out two verifiers, and the rule would be decided by a flag
/// nobody reads.
///
/// The **same** shape as `crate::chain::HopProvider` — the chain's own
/// provider — and for the same reason: every host needs its **own** trust
/// decision and its **own** password source, and a provider is asked **by the
/// host**, so the two cannot come apart.
pub trait TargetProvider: Send + Sync {
    /// The trust decision, the password source and the seams of this host.
    fn hop(&self, target: &ConnectTarget, resolved: &ResolvedHost) -> Hop;

    /// Whether the **legacy (weak) algorithms** are offered for this host.
    ///
    /// The default is `false`: a connect that nobody asked to be weak is not
    /// weak, and the caller that knows the product's settings answers this.
    fn legacy_algorithms(&self, _target: &ConnectTarget, _resolved: &ResolvedHost) -> bool {
        false
    }

    /// Whether a missing identity file the resolution names is fatal.
    ///
    /// The default is **`true`**, the strict rule: a caller that says nothing
    /// keeps the behaviour every door had before the flag existed, which is
    /// what an explicit `-i PATH` needs. The window answers `false`, because
    /// the key path of a bookmark is a fact of the SSH config and a missing one
    /// is a warning OpenSSH continues past; the password or
    /// keyboard-interactive method the host allows is then still tried.
    fn missing_identity_is_fatal(&self) -> bool {
        true
    }

    /// `ssh.max_auth_attempts`, as the caller read it. The default is the
    /// schema's own.
    fn max_auth_attempts(&self) -> u8 {
        crate::connect::default_max_auth_attempts()
    }

    /// `ssh.connect_timeout_ms`, as the caller read it. The default is the
    /// schema's own.
    fn connect_timeout(&self) -> std::time::Duration {
        crate::connect::default_connect_timeout()
    }
}

/// Why a connect did not produce a session.
///
/// A **named** enum, because the window has to do something with it: put it in
/// the status strip and leave the tab open. A string can be printed; an enum
/// can be matched on to decide whether a retry is worth offering.
#[derive(Debug)]
pub enum TargetError {
    /// The chain was refused — before any connection was made.
    Chain(ChainError),
    /// The connect itself failed.
    Connect(ConnectError),
    /// The host's own configuration carries a directive this build does **not**
    /// honour.
    ///
    /// ## Why this is a variant of its own
    ///
    /// Because the person has to be able to tell it from a connect that
    /// failed: a refused port and a refused *configuration* send the reader to
    /// two different places, and the second one is **their own file**. The
    /// sentence names the directive and the `file:line` it was written on.
    ///
    /// The refusal is **before the dial** — a session that was opened around a
    /// directive the person wrote is a session that did something they did not
    /// ask for.
    Unsupported {
        /// The host the refusal is about.
        alias: String,
        /// The directives, each with the place it was written.
        directives: Vec<UnsupportedDirective>,
    },
    /// The host's own configuration carries **forwards** and this caller does
    /// **not** start them.
    ///
    /// ## Why the refusal is here and not in the unsupported list
    ///
    /// Because the forwards are **honoured** — the session commands run them —
    /// and a caller that does not run them would open a session **around** a
    /// directive the person wrote, which is the fault the unsupported list
    /// exists to prevent. So the rule is: **a caller says what it does with
    /// them**, and a caller that cannot start them refuses the host **by
    /// name** instead of ignoring the line.
    ForwardsNotStarted {
        /// The host the refusal is about.
        alias: String,
        /// The directives, each with the place it was written.
        directives: Vec<emuterra_sshconf::forwards::ForwardDirective>,
    },
}

/// What a caller does with the host's **configured forwards**.
///
/// ## Why it is the caller's answer and not the core's
///
/// Because the forwards are **the session's**, and not every connection is a
/// session: a **tunnel's** own connection and a **parallel run's** connection
/// are not the session the forwards belong to — starting them there would open
/// the same forward twice. And a caller that starts **none** of them (the
/// window, until it starts them) must **say so**, because a directive the
/// person believes is in force and is not is the fault this whole rule
/// exists for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigForwards {
    /// Start the forwards **with the session** — the session commands.
    Start,
    /// Do not start them here: this connection is **not** the session the
    /// forwards belong to (a tunnel's own connection, a parallel run's).
    Ignore,
    /// Do not start them, and **refuse the host** with the directive's name.
    Refuse,
}

impl std::fmt::Display for TargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetError::Chain(e) => write!(f, "{e}"),
            TargetError::Connect(e) => write!(f, "{e}"),
            TargetError::Unsupported { alias, directives } => {
                let sentences: Vec<String> = directives.iter().map(|d| d.sentence()).collect();
                write!(f, "{alias} is refused: {}", sentences.join("; "))
            }
            TargetError::ForwardsNotStarted { alias, directives } => {
                let sentences: Vec<String> = directives
                    .iter()
                    .map(|d| {
                        format!(
                            "the `{}` directive at {} is not started here",
                            d.kind.as_str(),
                            d.location.text()
                        )
                    })
                    .collect();
                write!(
                    f,
                    "{alias} is refused: {} — this command does not run the configuration's forwards; use `emt ssh`",
                    sentences.join("; ")
                )
            }
        }
    }
}

impl std::error::Error for TargetError {}

/// What a connect produced: the session and the chain it went through.
///
/// ## Why the chain is handed back
///
/// The **status bar** shows it (`k8s-1 → docker-1 → host`), and the bar is the
/// window's own. A chain the window cannot name is a chain the person cannot
/// see, and a session that went through two machines and shows one is a bar
/// that lies about what is in force.
pub struct Opened {
    /// The session.
    pub session: emuterra_sshcore::sync_session::SyncSession,
    /// The chain, in the order the hops are used. Empty for a host that is not
    /// behind a jump host.
    pub chain: Vec<String>,
    /// What was done with each hop's remembered answer, in the order the hops
    /// ran ([`crate::password::PasswordSaveReport::worth_saying`] is what the front
    /// end filters on).
    ///
    /// ## Why the connect hands this back
    ///
    /// Because the person ticked *Remember the password* and the only place that
    /// knows whether the store took it is the commit, which runs **here** and not in
    /// the window or the terminal. A `Vec` because a chain parks an answer at every
    /// hop, and a hop whose vault is locked is that hop's news.
    ///
    /// It carries the target, the store's **name** and the store's reason — never
    /// the secret.
    pub password_reports: Vec<crate::password::PasswordSaveReport>,
    /// The host's own **configured forwards** — the `LocalForward`,
    /// `RemoteForward` and `DynamicForward` lines of its `ssh_config`, each with
    /// the place it was written.
    ///
    /// ## Why the connect hands this back
    ///
    /// Because the forwards are **the session's**, and the session is opened
    /// here: the caller starts them and they live as long as the session does.
    /// The **resolution** is the one pass that knows which lines belong to this
    /// alias, so the directives travel with the result instead of being read a
    /// second time by the caller.
    ///
    /// They are **not** refused any more — the build honours them — and a
    /// caller that starts them says so with
    /// [`ConfigForwards::Start`] (the session commands and the window).
    pub forwards: Vec<emuterra_sshconf::forwards::ForwardDirective>,
}

/// Everything a connect needs, decided **before** anything is dialled.
///
/// ## Why this is a type of its own
///
/// Because the rules that decide **what** to connect to — the resolution, the
/// refusal of a directive this build does not honour and the validation
/// of the `ProxyJump` chain — are the same rules for every front end, and a
/// front end that opens the session in a different **mode** (a terminal, or a
/// command) still has to obey them.
///
/// So the rules live in **one** function, [`prepare_target`], and the callers
/// are [`open_target`] (the window's and the shell's terminal session) and the
/// caller that opens the session for a **command** — the CLI's `exec`. A
/// second implementation of the refusal would be a second answer to "may this
/// host be connected to", and the two would drift the moment a rule changed.
pub struct Prepared {
    /// The host, resolved — the **one** resolution the connect uses.
    pub host: ResolvedHost,
    /// The parsed config — the chain builder's own input.
    pub parsed: ParsedConfig,
    /// The options a **hop** is resolved with.
    pub hop_opts: ResolveOpts,
    /// The chain, validated: the host itself, or the host behind its hops.
    pub chain: Vec<ResolvedHost>,
    /// The **forwarding directives** of this host's own configuration — the
    /// `LocalForward`, `RemoteForward` and `DynamicForward` lines, and the
    /// command line's `-o` ones.
    ///
    /// ## Why they travel with the preparation
    ///
    /// Because the session's forwards are **the session's**, and the session
    /// is opened from this preparation: the caller starts them and they live
    /// as long as the session does.
    ///
    /// They are **not** refused any more: the build honours them.
    pub forwards: Vec<emuterra_sshconf::forwards::ForwardDirective>,
}

/// Resolves the target, refuses what this build does not honour and validates
/// the chain — **before** anything is dialled.
///
/// The three rules, in this order:
///
/// 1. the target is resolved **once** (through the [`TargetResolver`]);
/// 2. the **unsupported directives** are refused — the file's own and
///    the command line's, because they are **one** rule;
/// 3. the chain is **validated** — a cycle costs no connection at all — and
///    every hop's own directives are refused too.
///
/// ## The **forwards** and what the caller does with them
///
/// The config's `LocalForward`, `RemoteForward` and `DynamicForward` are
/// **honoured**, and they travel with the [`Prepared`] so the caller can
/// start them. What the caller says about them is [`ConfigForwards`]: `Start`
/// for a session, `Ignore` for a connection that is not the session the
/// forwards belong to, and `Refuse` for a door that starts none — because a
/// directive the person believes is in force and is not is the fault this
/// rule exists to prevent.
///
/// Nothing here opens a socket, and that is the point: a caller that opens
/// the session in its own mode still refuses the same hosts.
pub fn prepare_target(
    target: &ConnectTarget,
    resolver: &dyn TargetResolver,
    max_depth: usize,
    forwards: ConfigForwards,
) -> Result<Prepared, TargetError> {
    let resolution = resolver.resolve(target);
    let host = resolution.host;
    // The **forwarding directives** of the host's own configuration — they are
    // **not** refused (they are honoured), and the session's forwards run
    // them.
    let forwards_of_the_host = host.forwards.clone();

    // **The unsupported directives**: the host's own configuration
    // carries a line this build does not honour, and the connect would be made
    // **around** it — straight to a host the config says a proxy command
    // carries the connection to, with no tunnel the config says is there.
    //
    // The refusal is **here**, before the chain is built and before anything
    // is dialled: a session that was opened around a directive the person
    // wrote is a session that did something they did not ask for.
    //
    // The **file's** directives come with the resolution (the resolution is
    // the pass that knows which blocks belong to this alias — and which of
    // them live in a file the config `Include`s), and the **command line's**
    // are checked here: the two are **one rule**, and the command line is the
    // door a `-L` comes through.
    let mut unsupported = host.unsupported.clone();
    unsupported.extend(unsupported_in_command_line(&target.command_line));
    if !unsupported.is_empty() {
        return Err(TargetError::Unsupported {
            alias: target.name.clone(),
            directives: unsupported,
        });
    }

    // The **forwards**: a caller that starts none of them **refuses** the
    // host by name — never a silent ignore.
    if forwards == ConfigForwards::Refuse && !forwards_of_the_host.is_empty() {
        return Err(TargetError::ForwardsNotStarted {
            alias: target.name.clone(),
            directives: forwards_of_the_host,
        });
    }

    // The **chain**: the hops, validated **before** anything is dialled. A
    // chain that comes back to a host it has already gone through is refused
    // here, and the refusal costs no connection at all.
    let config_resolver = emuterra_sshconf::chain::ConfigResolver::new(
        resolution.parsed.clone(),
        resolution.hop_opts.clone(),
    );
    let chain = emuterra_sshconf::chain::validate_chain(&host, &config_resolver, max_depth)
        .map_err(TargetError::Chain)?;

    // A **hop** is a host of its own, and its own configuration may carry a
    // directive this build does not honour. The chain's last element is the
    // target itself — which was checked above — so the hops are the ones
    // before it.
    for hop in chain.iter().take(chain.len().saturating_sub(1)) {
        if !hop.unsupported.is_empty() {
            return Err(TargetError::Unsupported {
                alias: hop.alias.clone(),
                directives: hop.unsupported.clone(),
            });
        }
    }

    Ok(Prepared {
        host,
        parsed: resolution.parsed,
        hop_opts: resolution.hop_opts,
        chain,
        forwards: forwards_of_the_host,
    })
}

/// Opens a session for `target` — **the** way a session is opened.
///
/// ## What happens, in order
///
/// 1. The target is **prepared** ([`prepare_target`]): resolved once, the
///    unsupported directives refused and the chain validated — all of
///    it **before** anything is dialled.
/// 2. The provider is asked for the host's parts, **from that resolution** —
///    the verifier is built from it, so the trust decision and the connect
///    cannot disagree about what the host is.
/// 3. The session is opened: through the chain when there is one, directly
///    otherwise.
///
/// ## The chain
///
/// A host behind a jump host is dialled through the hop: every hop is a full
/// connection with its own trust decision and its own password, and the next
/// hop's bytes travel through the previous one's `direct-tcpip` channel.
pub fn open_target(
    target: &ConnectTarget,
    resolver: &dyn TargetResolver,
    provider: Arc<dyn TargetProvider>,
    window: WindowSize,
    max_depth: usize,
) -> Result<Opened, TargetError> {
    open_target_with_forwards(
        target,
        resolver,
        provider,
        window,
        max_depth,
        ConfigForwards::Refuse,
    )
}

/// Opens a session for `target`, and says what the caller does with the
/// host's **configured forwards**.
///
/// A door that starts **none** of the forwards refuses a host whose config
/// names them — a directive the person believes is in force must not be
/// silently ignored.
///
/// The **window** and the **session commands** open the same host through
/// [`open_target_with_forwards`] with [`ConfigForwards::Start`]: they start
/// the forwards with the session.
pub fn open_target_with_forwards(
    target: &ConnectTarget,
    resolver: &dyn TargetResolver,
    provider: Arc<dyn TargetProvider>,
    window: WindowSize,
    max_depth: usize,
    forwards: ConfigForwards,
) -> Result<Opened, TargetError> {
    let prepared = prepare_target(target, resolver, max_depth, forwards)?;
    let host = prepared.host;

    if prepared.chain.len() > 1 {
        // The host is **behind a jump host**.
        let hops = Arc::new(ChainProvider {
            target: target.clone(),
            provider: Arc::clone(&provider),
            outcomes: std::sync::Mutex::new(Vec::new()),
        });
        // The chain asks for a hop **on its own thread**, and the hop's outcome
        // handle is what the chain commits through. `ChainProvider` keeps a clone of
        // every handle it handed out, so the reports of every hop come back with the
        // session — a jump host whose vault refused the write is news, and a chain of
        // three is not one connect fewer.
        let session = connect_chain(
            prepared.chain.clone(),
            window,
            Arc::clone(&hops) as Arc<dyn crate::chain::HopProvider>,
        )
        .map_err(TargetError::Connect)?;
        return Ok(Opened {
            session,
            chain: crate::chain::chain_names(&prepared.chain),
            password_reports: hops.password_reports(),
            forwards: prepared.forwards,
        });
    }

    // The ordinary path: one host, one connection.
    let Hop {
        host_key,
        passwords,
        kbdint,
        passphrases,
        agent_forward,
        agent_add,
        add_keys,
        outcome,
    } = provider.hop(target, &host);
    let options = ConnectOptions {
        passphrases,
        agent_forward,
        agent_add,
        add_keys,
        legacy_algorithms: provider.legacy_algorithms(target, &host),
        // The window says `false` here and the CLI says `true`: OpenSSH's own
        // split between a config's missing `IdentityFile` and an explicit
        // `-i`, decided by the front end that knows which one it asked for.
        missing_identity_is_fatal: provider.missing_identity_is_fatal(),
        max_auth_attempts: provider.max_auth_attempts(),
        connect_timeout: provider.connect_timeout(),
    };
    match connect(&host, window, passwords, host_key, kbdint, options) {
        Ok(session) => {
            // The session is up: the password may be remembered, and what the store
            // did about it travels back with the session.
            let password_reports = outcome
                .as_ref()
                .map(|outcome| {
                    outcome.connected();
                    outcome.save_reports()
                })
                .unwrap_or_default();
            Ok(Opened {
                session,
                chain: Vec::new(),
                password_reports,
                forwards: prepared.forwards,
            })
        }
        Err(e) => {
            // The connect failed: the answer is thrown away, and nothing is written.
            if let Some(outcome) = &outcome {
                outcome.failed();
            }
            Err(TargetError::Connect(e))
        }
    }
}

/// Whether one host of a chain is offered the legacy algorithms: the target by
/// the name it was asked for, a jump host by its own.
pub(crate) fn hop_legacy_algorithms(
    provider: &dyn TargetProvider,
    target: &ConnectTarget,
    hop: &ResolvedHost,
    is_target: bool,
) -> bool {
    if is_target {
        provider.legacy_algorithms(target, hop)
    } else {
        provider.legacy_algorithms(&ConnectTarget::named(&hop.alias), hop)
    }
}

/// The chain's own provider, over the target's provider.
///
/// The chain's API (`crate::chain::HopProvider`) asks for a hop and nothing
/// else, and the target's asks for the target **and** the hop — because the
/// target's policy belongs to the connect and not to the hop. This adapter is
/// the one place the two are joined, and it is in the core so that the window
/// and the CLI cannot each write their own.
///
/// It is **public** because a front end that opens a chain of its own — the
/// command line's `ssh HOST -- CMD` through a jump host — needs the same
/// adapter: the chain's API asks for a hop, and the front end's provider
/// answers for a target and a hop at once.
pub struct ChainProvider {
    target: ConnectTarget,
    provider: Arc<dyn TargetProvider>,
    /// A clone of every hop's **outcome handle**, in the order the hops were asked
    /// for. The chain commits through those handles (`connect::open_chain`), and the
    /// handles keep what each commit did — which is the only way the reports of a
    /// second and third hop reach the front end that opened the chain.
    outcomes: std::sync::Mutex<Vec<crate::password::PasswordOutcome>>,
}

impl ChainProvider {
    /// The adapter over a front end's provider.
    ///
    /// `target` is the target the chain is for: the front end's provider is
    /// asked for a hop **in the target's name**, because that is the question
    /// its own policy answers.
    pub fn new(target: ConnectTarget, provider: Arc<dyn TargetProvider>) -> Self {
        Self {
            target,
            provider,
            outcomes: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// What the hops' stores did with their answers, taken once, in hop order.
    pub fn password_reports(&self) -> Vec<crate::password::PasswordSaveReport> {
        let handles: Vec<crate::password::PasswordOutcome> = self
            .outcomes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        handles
            .iter()
            .flat_map(crate::password::PasswordOutcome::save_reports)
            .collect()
    }
}

impl HopProvider for ChainProvider {
    fn hop(&self, hop: &ResolvedHost) -> Hop {
        let parts = self.provider.hop(&self.target, hop);
        if let Some(outcome) = &parts.outcome {
            self.outcomes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(outcome.clone());
        }
        parts
    }

    fn legacy_algorithms(&self, hop: &ResolvedHost, is_target: bool) -> bool {
        hop_legacy_algorithms(self.provider.as_ref(), &self.target, hop, is_target)
    }

    /// The target's provider decides, so a chain the window opens and a
    /// single host it opens believe the same rule about a missing key.
    fn missing_identity_is_fatal(&self) -> bool {
        self.provider.missing_identity_is_fatal()
    }

    fn max_auth_attempts(&self) -> u8 {
        self.provider.max_auth_attempts()
    }

    fn connect_timeout(&self) -> std::time::Duration {
        self.provider.connect_timeout()
    }
}

/// The resolution of `target` against the config at `ssh_config`.
///
/// The convenience the window and the CLI both want: **one** read of the file,
/// **one** resolution, and the target's overrides applied through the
/// command-line layer.
pub fn resolve_target(target: &ConnectTarget, ssh_config: &Path) -> ResolvedHost {
    let resolver = ConfigTargetResolver::new(ssh_config);
    resolver.resolve(target).host
}

/// The resolution of the target **and the config's own pieces**.
///
/// The chain builder needs the resolver, and the resolver needs the parsed
/// config — so the file is read **once** and the pieces are handed over
/// together. Two reads of a file a person can edit are two answers, and the
/// chain could disagree with the resolution it was built from.
///
/// The options that come back are the **hop's** — the command line is not among
/// them, because it was given for the target.
pub fn resolve_target_with_config(
    target: &ConnectTarget,
    ssh_config: &Path,
) -> (ResolvedHost, ParsedConfig, ResolveOpts) {
    let resolver = ConfigTargetResolver::new(ssh_config);
    let resolution = resolver.resolve(target);
    (resolution.host, resolution.parsed, resolution.hop_opts)
}

// ---------------------------------------------------------------------------
// The name a person types
// ---------------------------------------------------------------------------

/// Where a connect's name came from.
///
/// ## Why the origin is worth carrying
///
/// Because the three names are **three different things** and a person who is
/// told "that host is not in your config" deserves to know *which* of the
/// three was meant: a bookmark the program found, an alias of the file, or an
/// address that was written out. The window's status strip shows the refusal,
/// and this is what makes the refusal say which door was tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOrigin {
    /// A **bookmark** of the person's own — `bookmarks.toml`.
    Bookmark,
    /// An **alias** of the SSH config.
    ConfigAlias,
    /// An **address** written out: `user@host[:port]`.
    Address,
}

/// The target a name stands for, and **where the name came from**.
#[derive(Debug, Clone)]
pub struct TargetChoice {
    /// The target — what the connect will use.
    pub target: ConnectTarget,
    /// Where the name came from.
    pub origin: TargetOrigin,
}

/// The target a name stands for — **the one way a name becomes a host**.
///
/// ## Why this is here and not in the window
///
/// Because a name is **one** thing with **three** meanings, and the window and
/// the shell must not each decide what a name means:
///
/// 1. a **bookmark** of the person's own — the sidebar's rows are bookmarks, and
///    a bookmark whose name differs from its hostname must dial the
///    **hostname**;
/// 2. an **alias** of the SSH config — what the window has always done;
/// 3. an **address** written out — `user@host[:port]`, which is what a person
///    types when the host is in no file at all.
///
/// ## The order
///
/// The **bookmark** first, then the **alias**, then the **address** — and the
/// order is not arbitrary:
///
/// * a bookmark is the person's own record of a session, so it is the most
///   specific answer and it wins over a file;
/// * an alias is a **name** in a file, and a file's name is checked before a
///   text is read as an address, because `Host web-1.example.com` in a config
///   is an **alias** and not an address — the two would otherwise be two
///   answers to one name;
/// * the address is the last door, because it is the one that is **read** as
///   something rather than **looked up**.
///
/// ## The values a bookmark carries
///
/// A bookmark that sets **values** of its own carries them as **command-line
/// directives** — `Hostname`, `User`, `Port` and the host's own `IdentityFile` —
/// and not as the target's own
/// `user` and `port` fields alone. The reason is the **host name**: the
/// target's `name` is the alias the config is asked about, and the config's
/// own `HostName` for that alias would win over the bookmark's. Putting the
/// bookmark's host name on the **command line** puts it *before* the file
/// (`ssh_config(5)`: "the first obtained value for each parameter is used"),
/// and the bookmark is then over the config — which is exactly the layering
/// `emuterra_session::hosts` draws for the sidebar.
///
/// A bookmark that sets **no** value of its own — the shape the import writes
/// — is a **pointer** to a config alias, and it keeps resolving through that
/// alias: the values stay in `~/.ssh/config`.
///
/// ## The refusal
///
/// A name that is **none** of the three is an error with a **sentence**, and
/// not a connect that fails later with "could not resolve": the person typed
/// something, and the program has to say what it did not understand.
pub fn target_for(
    name_or_text: &str,
    ssh_config: &Path,
    bookmarks: Option<&Path>,
) -> Result<TargetChoice, String> {
    let text = name_or_text.trim();
    if text.is_empty() {
        return Err("there is no host to connect to".to_string());
    }

    // ---- 1. a bookmark of the person's own ------------------------------------
    if let Some(path) = bookmarks {
        match BookmarkStore::new(path.to_path_buf()).load() {
            Ok(all) => {
                if let Some(bookmark) = all.iter().find(|b| b.name == text) {
                    return Ok(TargetChoice {
                        target: target_of_bookmark(bookmark),
                        origin: TargetOrigin::Bookmark,
                    });
                }
            }
            Err(e) => {
                // A file that cannot be read is **not** a refusal: the connect
                // may still be to an alias or an address, and the reason goes
                // to the log rather than to the status strip.
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "the bookmarks could not be read, so no bookmark is matched"
                );
            }
        }
    }

    // `user@name[:port]` of a saved host is that host.
    if text.contains(['@', ':']) {
        if let Some((_, target)) = bookmarks.and_then(|path| typed_saved_host(text, path)) {
            return Ok(TargetChoice {
                target,
                origin: TargetOrigin::Bookmark,
            });
        }
    }

    // ---- 2. an alias of the SSH config ----------------------------------------
    if is_config_alias(text, ssh_config) {
        return Ok(TargetChoice {
            target: ConnectTarget::named(text),
            origin: TargetOrigin::ConfigAlias,
        });
    }

    // ---- 3. an address written out -------------------------------------------
    if looks_like_an_address(text) {
        let hop = parse_jump_hop(text).map_err(|e| format!("`{text}` is not a host: {e}"))?;
        return Ok(TargetChoice {
            target: ConnectTarget {
                // The **host** is the name: OpenSSH matches the `Host` patterns
                // of the config against the host part of `user@host`, not
                // against the whole text.
                name: hop.host,
                port: hop.port,
                user: hop.user,
                policy: None,
                command_line: Vec::new(),
            },
            origin: TargetOrigin::Address,
        });
    }

    Err(format!(
        "`{text}` is not a bookmark, not a host of the SSH config, and not an address — \
         a host is written as `user@host` or `user@host:port`"
    ))
}

/// The target a **bookmark** stands for.
///
/// ## The pointer
///
/// A bookmark that sets no value of its own is a pointer to a config alias:
/// the alias is the name, and the values stay in `~/.ssh/config`.
///
/// ## The values
///
/// A bookmark that sets values of its own carries them over the config: the
/// host name, the user, the port and the **private key** become **command-line
/// directives**, so they are obtained **before** the file and win over it.
///
/// ## Why the key is one of them
///
/// `IdentityFile` **accumulates** (`LIST_DIRECTIVES`), so the bookmark's entry
/// is put **first**: it is the key the connect offers first, which is what
/// `IdentitiesOnly` and OpenSSH's own `-i` order mean.
///
/// A pointer bookmark carries it too. A rotation on a host of the config leaves
/// the values in the file and writes **only** the key into the bookmark, and a
/// pointer that dropped the key would be a host that quietly went back to the
/// old one.
fn target_of_bookmark(bookmark: &Bookmark) -> ConnectTarget {
    // The bookmark's own key, as the directive that wins over the file.
    let identity = bookmark
        .identity_file()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| ("IdentityFile".to_string(), value.to_string()))
        .into_iter()
        // The bookmark's own `StrictHostKeyChecking`: on the command-line
        // layer it is obtained before the file and wins, so the verifier and
        // the host-key prompt see the bookmark's policy.
        .chain(bookmark.strict_host_key_checking.map(|mode| {
            (
                "StrictHostKeyChecking".to_string(),
                mode.as_str().to_string(),
            )
        }))
        .collect::<Vec<_>>();
    if bookmark.is_alias_only() {
        let alias = bookmark
            .alias
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(bookmark.name.as_str());
        return ConnectTarget {
            command_line: identity,
            ..ConnectTarget::named(alias)
        };
    }
    let mut command_line = identity;
    let hostname = bookmark.hostname.trim();
    if !hostname.is_empty() {
        command_line.push(("Hostname".to_string(), hostname.to_string()));
    }
    if let Some(proxy_jump) = bookmark
        .passthrough
        .get("proxy_jump")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        command_line.push(("ProxyJump".to_string(), proxy_jump.to_string()));
    }
    let port = (bookmark.port != 0).then_some(bookmark.port);
    let user = if bookmark.user.trim().is_empty() {
        None
    } else {
        Some(bookmark.user.trim().to_string())
    };
    ConnectTarget {
        name: bookmark.name.clone(),
        port,
        user,
        policy: None,
        command_line,
    }
}

/// The resolution of a **bookmark** — what the terminal dials for it.
///
/// The bookmark's own address, port, user, key and jump host win over the
/// config's block of the same name; a pointer bookmark keeps resolving through
/// its config alias. This is [`target_of_bookmark`] followed by
/// [`resolve_target`], and nothing else.
pub fn resolve_bookmark(bookmark: &Bookmark, ssh_config: &Path) -> ResolvedHost {
    let mut host = resolve_target(&target_of_bookmark(bookmark), ssh_config);
    mark_bookmark_strict(&mut host, bookmark);
    host
}

/// [`resolve_bookmark`] over a config the caller has already parsed — for a
/// caller that resolves every saved host in one go.
pub fn resolve_bookmark_with(
    bookmark: &Bookmark,
    parsed: &ParsedConfig,
    opts: &ResolveOpts,
) -> ResolvedHost {
    let target = target_of_bookmark(bookmark);
    let mut opts = opts.clone();
    opts.command_line = directives(&target);
    let mut host = emuterra_sshconf::resolve_with(parsed, &target.name, &opts);
    mark_bookmark_strict(&mut host, bookmark);
    host
}

/// The origin a bookmark's own `StrictHostKeyChecking` is reported from.
///
/// The value reached the resolution through the command-line layer, and the
/// resolver reports that layer as `<command line>`; the person set it in the
/// bookmark, so the origin says so (`<bookmark>`, the bookmark's name as the
/// block).
pub const BOOKMARK_SOURCE: &str = "<bookmark>";

/// Re-labels the origin of `StrictHostKeyChecking` as the bookmark's, when the
/// bookmark overrides it.
pub fn mark_bookmark_strict(host: &mut ResolvedHost, bookmark: &Bookmark) {
    if bookmark.strict_host_key_checking.is_some() {
        host.origins.insert(
            "stricthostkeychecking".to_string(),
            emuterra_sshconf::Origin {
                file: std::path::PathBuf::from(BOOKMARK_SOURCE),
                line: 0,
                block: bookmark.name.clone(),
            },
        );
    }
}

/// The bookmark that covers a name: by its own name first, then by its alias.
///
/// The name comes first because it is what the person sees; an alias is how a
/// script names a host that points into the SSH config.
pub fn saved_host(name: &str, bookmarks: &Path) -> Option<Bookmark> {
    let all = BookmarkStore::new(bookmarks.to_path_buf()).load().ok()?;
    all.iter()
        .find(|b| b.name == name)
        .or_else(|| {
            emuterra_session::import::covering_bookmarks(&all, name)
                .first()
                .copied()
        })
        .cloned()
}

/// The saved host a typed text stands for, and the target that dials it: the
/// text as a whole first, then the name in `user@name[:port]`, with the typed
/// user and port over the saved ones.
pub(crate) fn typed_saved_host(text: &str, bookmarks: &Path) -> Option<(Bookmark, ConnectTarget)> {
    if let Some(bookmark) = saved_host(text, bookmarks) {
        let target = target_of_bookmark(&bookmark);
        return Some((bookmark, target));
    }
    if !text.contains(['@', ':']) {
        return None;
    }
    let hop = parse_jump_hop(text).ok()?;
    let bookmark = saved_host(&hop.host, bookmarks)?;
    let mut target = target_of_bookmark(&bookmark);
    target.user = hop.user.or(target.user);
    target.port = hop.port.or(target.port);
    Some((bookmark, target))
}

/// The resolution of a **host name** for every operation that dials a host
/// without opening a terminal: the key install and rotation, the server keys
/// and the CLI commands behind them.
///
/// ## One resolution
///
/// It is the terminal's own: a bookmark that covers the name (by its name or
/// its alias) is resolved with [`resolve_bookmark`]; otherwise
/// [`target_for`] decides (a host of the config, or an address written out).
/// A name that is none of these falls back to the config alone, which gives
/// the name itself as the host, as `ssh <name>` does.
///
/// Resolving the name against the config alone was the defect: a host that
/// only a bookmark defines was dialled as a DNS name.
pub fn resolve_host(name: &str, ssh_config: &Path, bookmarks: Option<&Path>) -> ResolvedHost {
    if let Some((bookmark, target)) = bookmarks.and_then(|path| typed_saved_host(name, path)) {
        let mut host = resolve_target(&target, ssh_config);
        mark_bookmark_strict(&mut host, &bookmark);
        return host;
    }
    match target_for(name, ssh_config, None) {
        Ok(choice) => resolve_target(&choice.target, ssh_config),
        Err(_) => crate::connect::resolve_alias(name, ssh_config),
    }
}

/// Whether the text is an **alias** of the SSH config.
///
/// ## Why the file is read here
///
/// Because "is this a host of the config?" is a question about the file, and
/// the answer has to come from the file and not from a guess: a name that is
/// not in the config and is not an address is a **refusal**, and a refusal
/// that is wrong is a refusal of a host the person has.
///
/// ## The cost
///
/// The file is read **twice** for one connect: once here, to learn the
/// aliases, and once by the resolver, which is the read that decides. The
/// second read is the one the connect uses, so a file that changes between the
/// two reads is resolved by the **later** read — the same file the connect
/// would have used without this function.
fn is_config_alias(text: &str, ssh_config: &Path) -> bool {
    let (parsed, _) = IncludeLoader::parse(ssh_config);
    let dir = ssh_config.parent().unwrap_or(ssh_config);
    let opts = ResolveOpts::new(dir);
    let report = parsed.scan_all(&opts);
    report.hosts.iter().any(|block| {
        block
            .patterns
            .iter()
            .any(|pattern| is_concrete_alias(pattern) && pattern == text)
    })
}

/// Whether the text is **written like an address**.
///
/// ## Why this question is asked at all
///
/// Because [`parse_jump_hop`] accepts **any** word as a host name, and a
/// function that accepted any word would make the refusal unreachable: every
/// typo would become a connect to a host called after the typo. So the text
/// has to **look** like an address before it is read as one.
///
/// ## What "looks like an address" means
///
/// * it carries a **user** (`root@host`) or a **port** (`host:2222`) — the two
///   things that make the text an address and not a name;
/// * or it is a **dotted** name — a host name or an address (`web-1.example.com`,
///   `192.0.2.10`) — where every character may be a letter, a digit, a dot or
///   a dash.
///
/// A word with no dot and no user and no port (`web-1`) is a **name**: a
/// bookmark or an alias, and nothing else.
fn looks_like_an_address(text: &str) -> bool {
    if text.contains('@') || text.contains(':') {
        return true;
    }
    text.contains('.')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}
