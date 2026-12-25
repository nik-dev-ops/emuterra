//! The **SSH runner** of a parallel run.
//!
//! ## What this is
//!
//! The **one** runtime, the **no prompt** rule, and the one task per host:
//!
//! * [`SshRunner`] implements [`emuterra_parallel::HostRunner`] and runs every
//!   host on **one** tokio runtime **it owns** — the runner, not the caller.
//!   The reason is F15: `connect_exec` opens a thread with a runtime of its
//!   own per session and parks it for ever, so forty-five hosts would mean
//!   forty-five parked threads and forty-five runtimes.
//! * [`NonInteractiveProvider`] is the provider of a parallel run: it answers
//!   from the **credential store** and the **session cache** and it **never
//!   asks a person**. A host whose key is unknown or changed, and a host whose
//!   password is not saved, are **row errors** with the sentence that names the
//!   command which fixes them.
//!
//! ## What a task is
//!
//! One host, one connection, one `exec` channel, one command:
//!
//! * the channel is opened with **no PTY** — a command is not a terminal;
//! * `TERM=dumb` is asked for through the **`env` request**, and a server that
//!   refuses it is **not** an error: the command runs anyway;
//! * the stdout and the stderr are kept **apart** and go into the sink as they
//!   arrive;
//! * a **cancel** closes the channel; the remote command is **not** killed;
//! * the row's exit status is the server's own.
//!
//! ## Sans-IO, where it can be
//!
//! The crate this module belongs to owns the connections, so this module is
//! not sans-IO — but everything that **decides** is: the resolution, the
//! refusal of what this build does not honour, the trust decision and the
//! sentences are all made **before** anything is dialled, and none of them
//! depends on a clock.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emuterra_parallel::{
    CancelSignal, HostRunner, OutputSink, RunError, RunErrorKind, TaskRequest,
};
use emuterra_secrets::{SecretKey, SecretStore};
use emuterra_sshconf::{ResolvedHost, StrictMode};
use emuterra_sshcore::{
    AddKeysPolicy, AgentAddDecider, AgentForwardDecider, BoxFuture, ChannelEvent, HostKeyVerifier,
    PassphraseRequest, PassphraseResponse, PassphraseSource, Password, PasswordRequest,
    PasswordResponse, PasswordSource, Secret, SshError,
};

use crate::connect::{
    connect_chain_on_current_runtime, connect_on_current_runtime, ConnectError, ConnectFailure,
    ConnectOptions,
};
use crate::host_key::{KnownHostsVerifier, NoDecider};
use crate::password::SessionCache;
use crate::target::{prepare_target, ConnectTarget, TargetError, TargetResolver};

/// How often the runner asks whether the task should stop.
///
/// The cancel signal is a **synchronous** question ("is the task cancelled?"),
/// and the runner is waiting for the channel's next event — so the question
/// has to be asked on a timer. A tenth of a second is short enough for a
/// person to see the run stop and long enough not to matter to the machine.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// The value of `TERM` a command runs with.
const TERM_VALUE: &str = "dumb";

/// The runner could not be built.
#[derive(Debug)]
pub enum RunnerError {
    /// The runtime the runner owns could not be built.
    Runtime(String),
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunnerError::Runtime(detail) => {
                write!(f, "the runner's runtime could not be built: {detail}")
            }
        }
    }
}

impl std::error::Error for RunnerError {}

/// The runner of a parallel run over real hosts.
///
/// ## The runtime is **its own**
///
/// The runner owns one tokio runtime, and every host of the run is connected
/// on it. The caller may await the runner on **another** runtime — the window
/// has one, and the command line has none — and the SSH work still happens on
/// the runner's.
///
/// ## The threads
///
/// One runtime, a **bounded** number of worker threads, and no thread per
/// host: the runner is what makes forty-five hosts fit into one process.
pub struct SshRunner {
    /// The one runtime every host of the run is connected on.
    runtime: tokio::runtime::Runtime,
    /// The resolver: the alias becomes a host here, **once**.
    resolver: Arc<dyn TargetResolver>,
    /// The provider: the trust decision and the credential of every host.
    provider: Arc<dyn RunProvider>,
    /// Whether the **legacy (weak) algorithms** are offered.
    ///
    /// The other seams of a connect — the passphrase source and the two agent
    /// decisions — belong to the **host**, and the provider is what knows them
    /// ([`Hop`]). Only this one is a property of the **run**, so only this one
    /// is kept here.
    legacy_algorithms: bool,
    /// The run's **command-line directives**, applied to **every** host of it.
    ///
    /// These are the pairs `emt ssh -J` and `emt exec -J` hand the
    /// core — a `ProxyJump` hop, an `IdentityFile` — and they reach the
    /// resolver through the very same door: [`prepare_target`] puts the layer
    /// **before** the config file, so a directive named on the command line
    /// **replaces** the config's own. A run of forty-five hosts behind `-J
    /// bastion` is forty-five hosts reached through `bastion`, and it is the
    /// **same chain code** — the resolution, the cycle and depth check, and the
    /// hops dialled one after another — that the two session commands use.
    command_line: Vec<(String, String)>,
}

impl SshRunner {
    /// The runner over a resolver and a provider.
    ///
    /// The two are arguments because they are the two **decisions** of a
    /// connect — which host this is, and how it is trusted and authenticated —
    /// and a runner that made them itself would be a runner with a policy.
    pub fn new(
        resolver: Arc<dyn TargetResolver>,
        provider: Arc<dyn RunProvider>,
    ) -> Result<Self, RunnerError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| RunnerError::Runtime(error.to_string()))?;
        Ok(Self {
            runtime,
            resolver,
            provider,
            legacy_algorithms: false,
            command_line: Vec::new(),
        })
    }

    /// The runner over the config at `ssh_config`.
    ///
    /// The convenience the command line wants: a path and a provider, and the
    /// resolver that reads the file.
    pub fn over_config(
        ssh_config: impl Into<PathBuf>,
        provider: Arc<dyn RunProvider>,
    ) -> Result<Self, RunnerError> {
        let resolver = Arc::new(crate::target::ConfigTargetResolver::new(ssh_config.into()));
        Self::new(resolver, provider)
    }

    /// The runner over the **hosts of the product**: the config's and the saved
    /// ones.
    pub fn over_hosts(
        ssh_config: impl Into<PathBuf>,
        bookmarks: Option<PathBuf>,
        provider: Arc<dyn RunProvider>,
    ) -> Result<Self, RunnerError> {
        let resolver =
            crate::target::ConfigTargetResolver::new(ssh_config.into()).with_saved_hosts(bookmarks);
        Self::new(Arc::new(resolver), provider)
    }

    /// The runner with the **legacy (weak) algorithms** offered.
    ///
    /// The runner does not read the settings itself.
    pub fn with_legacy_algorithms(mut self, legacy: bool) -> Self {
        self.legacy_algorithms = legacy;
        self
    }

    /// The runner with the run's **command-line directives**.
    ///
    /// The caller is the one that reads the flags — `emt run -J HOP` is a
    /// `ProxyJump` pair, and the window's parallel panel has no flag at all —
    /// and the runner only carries the pairs to every host's resolution. Empty
    /// directives are the ordinary run: every host reached the way its own
    /// configuration says.
    pub fn with_command_line(mut self, command_line: Vec<(String, String)>) -> Self {
        self.command_line = command_line;
        self
    }

    /// Runs one command on one host — **blocking**.
    ///
    /// The door for a caller that has no runtime of its own: the command line
    /// runs on a thread, not on an event loop, and the runner's runtime is
    /// right there.
    pub fn run_blocking(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        self.runtime.block_on(self.run_task(request, sink, cancel))
    }

    /// Runs one command on one host.
    ///
    /// The work happens on the runner's **own** runtime; this future only
    /// carries the output to the sink and watches the cancel signal.
    async fn run_task(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        let alias = request.target.alias().to_string();
        let command = request.command.clone();

        // The resolution is a **file read**, so it happens off the event loop
        // — on the runner's runtime, where a blocking task belongs.
        let resolver = Arc::clone(&self.resolver);
        let name = alias.clone();
        let command_line = self.command_line.clone();
        let prepared = self
            .runtime
            .spawn_blocking(move || {
                // The **command line** is the layer the run's own flags sit on,
                // and it is handed to the same resolution a session's `-J`
                // uses — the directives are not read twice.
                let mut target = ConnectTarget::named(name);
                target.command_line = command_line;
                prepare_target(
                    &target,
                    resolver.as_ref(),
                    crate::chain::default_jump_max_depth(),
                    // A **parallel run's** connection is not the session the
                    // config's forwards belong to: the session's own door
                    // starts them.
                    crate::target::ConfigForwards::Ignore,
                )
            })
            .await;
        let prepared = match prepared {
            Ok(Ok(prepared)) => prepared,
            Ok(Err(error)) => return Err(target_error(&alias, error)),
            Err(error) => {
                return Err(RunError::new(
                    RunErrorKind::Other,
                    format!("the resolution of `{alias}` could not be read: {error}"),
                ))
            }
        };

        let host = prepared.host;

        // The seams of **this** host: its trust decision, its agent seams and
        // its credential.
        let seams = self.provider.seams(&host);
        let credential = self.provider.credential(&host);

        // A host **behind a jump host** is reached **through** the chain: the
        // hops are dialled one after another, every one of them with its own
        // trust decision and its own credential, and the target's connection
        // is opened on the last hop's channel. The provider of the hops is the
        // run's own provider — a run asks nobody, and a hop is a host like any
        // other.
        let chain = prepared.chain.clone();
        let hops = if chain.len() > 1 {
            Some(Arc::new(RunHopProvider::new(Arc::clone(&self.provider)))
                as Arc<dyn crate::chain::HopProvider>)
        } else {
            None
        };

        let (events, mut received) = tokio::sync::mpsc::channel::<Event>(64);
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let legacy_algorithms = self.legacy_algorithms;
        let alias_for_task = alias.clone();
        let mut handle = Some(self.runtime.spawn(async move {
            run_the_command(
                Task {
                    host,
                    seams,
                    credential,
                    command,
                    legacy_algorithms,
                    alias: alias_for_task,
                    chain,
                    hops,
                },
                events,
                stopped,
            )
            .await
        }));

        let mut stop = Some(stop);
        loop {
            tokio::select! {
                event = received.recv() => {
                    match event {
                        Some(Event::Stdout(bytes)) => sink.stdout(&bytes),
                        Some(Event::Stderr(bytes)) => sink.stderr(&bytes),
                        // The task is over: its sender is gone.
                        None => break,
                    }
                }
                _ = tokio::time::sleep(CANCEL_POLL) => {
                    if cancel.is_cancelled() {
                        // The channel is closed and the remote command is
                        // **not** killed.
                        if let Some(stop) = stop.take() {
                            let _ = stop.send(());
                        }
                        if let Some(handle) = handle.take() {
                            let _ = handle.await;
                        }
                        return Err(RunError::new(
                            RunErrorKind::Other,
                            format!("the task on `{alias}` was cancelled"),
                        ));
                    }
                }
            }
        }

        match handle.take() {
            Some(handle) => match handle.await {
                Ok(result) => result,
                Err(error) => Err(RunError::new(
                    RunErrorKind::Other,
                    format!("the task on `{alias}` ended unexpectedly: {error}"),
                )),
            },
            None => Err(RunError::new(
                RunErrorKind::Other,
                format!("the task on `{alias}` was cancelled"),
            )),
        }
    }
}

impl HostRunner for SshRunner {
    /// The trait's door: the future is awaited by the driver, and the **work**
    /// is done on the runner's own runtime.
    async fn run(
        &self,
        request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        self.run_task(request, sink, cancel).await
    }
}

/// Everything one task needs: the host, its seams and the command.
///
/// It is a struct because it travels together into the task on the runner's
/// runtime, and a list of seven parameters is a list somebody has to read in
/// the wrong order.
struct Task {
    /// The host, resolved.
    host: ResolvedHost,
    /// The seams of the host — the trust decision and the agent's.
    seams: RunSeams,
    /// The credential of the host, or `None`.
    credential: Option<Secret>,
    /// The command, with the tokens already substituted.
    command: String,
    /// Whether the weak algorithms are offered.
    legacy_algorithms: bool,
    /// The alias of the host — the name the row carries.
    alias: String,
    /// The **chain** of the host — the hops before it, and the host itself.
    ///
    /// Empty for a host that is dialled directly.
    chain: Vec<ResolvedHost>,
    /// The provider of the **hops** — the run's own provider, asked for a hop.
    ///
    /// `None` for a host that is dialled directly.
    hops: Option<Arc<dyn crate::chain::HopProvider>>,
}

/// One piece of a task's output, on its way to the sink.
enum Event {
    /// The command wrote to its standard output.
    Stdout(Vec<u8>),
    /// The command wrote to its standard error.
    Stderr(Vec<u8>),
}

/// The whole task: connect, `exec`, stream, and the exit status.
async fn run_the_command(
    task: Task,
    events: tokio::sync::mpsc::Sender<Event>,
    mut stopped: tokio::sync::oneshot::Receiver<()>,
) -> Result<u32, RunError> {
    let Task {
        host,
        seams,
        credential,
        command,
        legacy_algorithms,
        alias,
        chain,
        hops,
    } = task;
    let RunSeams {
        host_key,
        passwords: _,
        passphrases,
        agent_forward,
        agent_add,
        add_keys,
    } = seams;
    let options = ConnectOptions {
        passphrases,
        agent_forward,
        agent_add,
        add_keys,
        legacy_algorithms,
        // A parallel run is script-like: nobody typed an `-i` for this host,
        // but there is also nobody to ask, so a key the config names and the
        // disk does not have is a refusal that names the path rather than a
        // host that quietly tried something else.
        missing_identity_is_fatal: true,
        max_auth_attempts: crate::connect::default_max_auth_attempts(),
        connect_timeout: crate::connect::default_connect_timeout(),
    };

    // The hops' connections are bound **here**, outside the match, so that they
    // live to the end of the function: the target's bytes travel through their
    // channels, and a hop whose connection was dropped takes the target's with
    // it (CODE-B-2 — the binding used to live inside the arm's block and was
    // dropped before `open_session`).
    let (connection, _hop_connections) = match hops {
        // The host is **behind a jump host**: the chain is opened on this
        // runtime — the runner's own — and the hops' connections are kept
        // alive for as long as the target's is used.
        Some(hops) => match connect_chain_on_current_runtime(chain, hops).await {
            Ok(opened) => opened,
            Err(error) => return Err(chain_failure(&alias, error)),
        },
        // The ordinary path: one host, one connection.
        None => (
            connect_on_current_runtime(
                &host,
                Box::new(OnePasswordSource::new(credential)),
                host_key,
                None,
                options,
            )
            .await
            .map_err(|failure| connect_failure(&alias, failure))?,
            Vec::new(),
        ),
    };

    let mut channel = connection.open_session().await.map_err(|error| {
        RunError::new(
            RunErrorKind::Connection,
            format!("the channel of `{alias}` could not be opened: {error}"),
        )
    })?;

    // `TERM=dumb`: the request is **sent**, and whether the server takes it is
    // its own business — a refusal is not an error, and the command runs
    // anyway.
    if let Err(error) = channel.request_env("TERM", TERM_VALUE).await {
        tracing::debug!(alias = %alias, error = %error, "the TERM request could not be sent");
    }

    channel.exec(&command).await.map_err(|error| {
        RunError::new(
            RunErrorKind::Connection,
            format!("the command on `{alias}` was refused: {error}"),
        )
    })?;

    // The end of the command's input: a command that reads it (`cat`) has to
    // see it, or it waits for ever.
    let _ = channel.eof().await;

    let mut status = 0;
    let mut cancelled = false;
    loop {
        tokio::select! {
            event = channel.next_event() => {
                match event {
                    Some(ChannelEvent::Data(data)) => {
                        if events.send(Event::Stdout(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(ChannelEvent::ExtendedData { stream: 1, data }) => {
                        if events.send(Event::Stderr(data)).await.is_err() {
                            break;
                        }
                    }
                    // A stream the client does not know is put into the
                    // output: the server did not say where it belongs.
                    Some(ChannelEvent::ExtendedData { data, .. }) => {
                        if events.send(Event::Stdout(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(ChannelEvent::ExitStatus(code)) => status = code,
                    // Killed by a signal: 128 + the signal, as OpenSSH reports
                    // it, and the sentence goes to this host's error output.
                    Some(ChannelEvent::ExitSignal { name, message }) => {
                        status = emuterra_sshcore::exit_code_of_signal(&name);
                        let line = format!(
                            "{}\n",
                            emuterra_sshcore::describe_exit_signal(&name, &message)
                        );
                        if events.send(Event::Stderr(line.into_bytes())).await.is_err() {
                            break;
                        }
                    }
                    // The server took the `env` request — or did not. Neither
                    // is an error: the command runs either way.
                    Some(ChannelEvent::RequestAccepted) => {}
                    Some(ChannelEvent::RequestRefused) => {
                        tracing::debug!(alias = %alias, "the server refused the TERM request");
                    }
                    // EOF is not the end of the command: the exit status comes
                    // after it.
                    Some(ChannelEvent::Eof) => {}
                    Some(ChannelEvent::Close) | None => break,
                    Some(_) => {}
                }
            }
            _ = &mut stopped => {
                // The loop is left first, and the channel is closed **after**
                // it: the `next_event` future borrows the channel, and a
                // close inside this branch would be a second borrow of it.
                cancelled = true;
                break;
            }
        }
    }
    if cancelled {
        // The channel is closed; the remote command is **not** killed.
        let _ = channel.close().await;
        return Err(RunError::new(
            RunErrorKind::Other,
            format!("the task on `{alias}` was cancelled"),
        ));
    }
    Ok(status)
}

/// The seams of one host's connect, for a parallel run.
pub struct RunSeams {
    /// The host-key verifier — the trust decision of **this** host.
    pub host_key: Arc<dyn HostKeyVerifier>,
    /// The password source of the **window** — the one that asks.
    ///
    /// The runner does **not** hand it to the engine: the credential of
    /// [`RunProvider::credential`] is what the engine gets, and it is a
    /// **value**. The source is here because it is part of the host's seams,
    /// and a runner that handed it over would ask a person.
    pub passwords: Box<dyn PasswordSource>,
    /// The passphrase source of an encrypted key.
    ///
    /// `None` means nobody may be asked for one — and then an encrypted key
    /// fails with a **named** error instead of a question nobody sees.
    pub passphrases: Option<Box<dyn PassphraseSource>>,
    /// Who decides whether the agent is forwarded to this host.
    pub agent_forward: Option<Arc<dyn AgentForwardDecider>>,
    /// Who decides whether the key that was used is left in the agent.
    pub agent_add: Option<Arc<dyn AgentAddDecider>>,
    /// What happens to the key that was used (`AddKeysToAgent`).
    pub add_keys: AddKeysPolicy,
}

/// The provider of a parallel run.
///
/// ## The two questions
///
/// * [`credential`](RunProvider::credential) — "is there a credential for this
///   host, and what is it?" The answer is a **value**, read from the store and
///   the session cache.
/// * [`seams`](RunProvider::seams) — the trust decision and the agent's seams
///   of this host.
///
/// ## Why the credential is a **value**
///
/// Because the engine asks a password source **during** the authentication,
/// and the source of the window asks a **person** — forty-five times, in a
/// row, with nobody there. So the runner asks the credential **before** the
/// connect and hands the engine a source that gives exactly that value and
/// nothing else.
pub trait RunProvider: Send + Sync {
    /// The credential of this host — `None` when there is none and nobody may
    /// be asked for one.
    fn credential(&self, resolved: &ResolvedHost) -> Option<Secret>;

    /// The seams of this host.
    fn seams(&self, resolved: &ResolvedHost) -> RunSeams;
}

/// The provider of a parallel run: the **store**, the **cache**, and nobody.
///
/// ## What it never does
///
/// It never asks a person. A host whose key nobody has recorded and a host
/// whose password is not saved are **row errors**, and the row says which
/// command fixes it. Forty-five prompts are not a feature.
///
/// ## The trust decision
///
/// It is **strict**: the verifier is built with [`StrictMode::Yes`] and with
/// [`NoDecider`], so an unknown key and a changed key are both refused — and
/// the refusal names the command that fixes it.
pub struct NonInteractiveProvider {
    /// The credential store.
    store: Arc<dyn SecretStore>,
    /// The session cache — the design's promise that a password given once in
    /// this process is not asked for again.
    cache: Arc<SessionCache>,
    /// `ssh.store_known_hosts` — whether the store may be written at all.
    ///
    /// A parallel run writes **nothing**: the verifier is given the decider
    /// that refuses, so no key is ever stored and the flag only says whether
    /// the store is read.
    store_known_hosts: bool,
}

impl NonInteractiveProvider {
    /// The provider over a store and a session cache.
    pub fn new(
        store: Arc<dyn SecretStore>,
        cache: Arc<SessionCache>,
        store_known_hosts: bool,
    ) -> Self {
        Self {
            store,
            cache,
            store_known_hosts,
        }
    }

    /// The credential of this host — the **cache** first, then the **store**.
    fn stored_credential(&self, resolved: &ResolvedHost) -> Option<Secret> {
        let key = SecretKey::ssh(&resolved.hostname, resolved.port, &resolved.user);
        let secret = self.cache.get(&key).or_else(|| match self.store.get(&key) {
            Ok(secret) => secret,
            Err(error) => {
                // A store that cannot be read is not a reason to refuse the
                // connect: the key goes into the log, never the value.
                tracing::warn!(
                    user = %key.user,
                    error = %error,
                    "the password store could not be read"
                );
                None
            }
        });
        secret.map(|secret| Secret::new(secret.expose().to_string()))
    }
}

impl RunProvider for NonInteractiveProvider {
    fn credential(&self, resolved: &ResolvedHost) -> Option<Secret> {
        self.stored_credential(resolved)
    }

    fn seams(&self, resolved: &ResolvedHost) -> RunSeams {
        // The **strict** resolution: the policy of the config is replaced by
        // the policy of a parallel run, because a run that asks nobody cannot
        // ask about a key either.
        let mut strict = resolved.clone();
        strict.strict_host_key_checking = StrictMode::Yes;
        RunSeams {
            host_key: Arc::new(KnownHostsVerifier::new(
                &strict,
                self.store_known_hosts,
                Arc::new(NoDecider),
            )),
            passwords: Box::new(StoredPasswordSource {
                store: Arc::clone(&self.store),
                cache: Arc::clone(&self.cache),
                held: None,
            }),
            // The passphrase of an encrypted key: the store, and **nobody**.
            passphrases: Some(Box::new(StoredPassphraseSource {
                store: Arc::clone(&self.store),
                held: None,
            })),
            // The agent is **not** forwarded and **not** written to: a run is
            // not a session, and both are the person's decision.
            agent_forward: None,
            agent_add: None,
            add_keys: AddKeysPolicy::No,
        }
    }
}

/// The provider of a parallel run, built from the store, the cache and the
/// settings.
///
/// ## One answer for the window and the command line
///
/// The **window** and `emt run` must reach a host the same way: the
/// credential store, the session cache and **nobody**. The provider itself is
/// [`NonInteractiveProvider`], and this function is the one place that builds
/// it — the command line and the GUI binary both call this, so "which key says
/// whether the store may be read" has one answer and not two.
///
/// The **cache** is an argument and not something this builds: the window has
/// one cache per process and hands the same one to every connect, and a second
/// cache would be a second answer to "was this password already given".
pub fn run_provider(
    store: Arc<dyn SecretStore>,
    cache: Arc<SessionCache>,
    settings: &emuterra_session::Settings,
) -> Arc<dyn RunProvider> {
    Arc::new(NonInteractiveProvider::new(
        store,
        cache,
        settings.bool_or_default("ssh.store_known_hosts"),
    ))
}

/// The **weak (legacy) algorithms** of a parallel run.
///
/// ## The rule, and why it is the run's
///
/// So no host of a run asks for the weak algorithms on its own, `auto` is
/// `off` here, and `always` still turns them on for every host.
///
/// The rule is **here** and not in either front-end, because the window and
/// `emt run` must not disagree about whether a run offers the weak
/// algorithms.
pub fn run_legacy_allowed(settings: &emuterra_session::Settings) -> bool {
    crate::connect::legacy_allowed(
        crate::connect::LegacySetting::parse(settings.str_or_default("ssh.legacy_algorithms")),
        settings.bool_or_default("ssh.allow_legacy_algorithms_per_host"),
        false,
    )
}

/// The password source of the **window**'s seams, as a parallel run sees it.
///
/// It reads the store and the cache and never asks — but the runner does not
/// hand it to the engine either: the engine gets the credential the runner
/// read, as a value.
struct StoredPasswordSource {
    /// The credential store.
    store: Arc<dyn SecretStore>,
    /// The session cache.
    cache: Arc<SessionCache>,
    /// The secret that is being handed over — it has to live in the source
    /// while the answer exists.
    held: Option<Secret>,
}

impl PasswordSource for StoredPasswordSource {
    fn request(&mut self, request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        let key = SecretKey::ssh(request.host, request.port, request.user);
        let secret = self.cache.get(&key).or_else(|| match self.store.get(&key) {
            Ok(secret) => secret,
            Err(error) => {
                tracing::warn!(
                    user = %key.user,
                    error = %error,
                    "the password store could not be read"
                );
                None
            }
        });
        match secret {
            Some(secret) => {
                self.held = Some(Secret::new(secret.expose().to_string()));
                let held = self
                    .held
                    .as_ref()
                    .expect("the secret was just put into the source");
                Box::pin(async move { PasswordResponse::Provided(Password::new(held.expose())) })
            }
            // Nobody may be asked: there is no password and no person.
            None => Box::pin(async { PasswordResponse::Cancelled }),
        }
    }
}

/// The passphrase source of a parallel run: the **store**, and nobody.
struct StoredPassphraseSource {
    /// The credential store.
    store: Arc<dyn SecretStore>,
    /// The passphrase that is being handed over.
    held: Option<Secret>,
}

impl PassphraseSource for StoredPassphraseSource {
    fn request(&mut self, request: PassphraseRequest<'_>) -> BoxFuture<'_, PassphraseResponse> {
        let key = crate::passphrase::store_key(request.fingerprint);
        let found = match self.store.get(&key) {
            Ok(Some(secret)) => Some(Secret::new(secret.expose().to_string())),
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(
                    fingerprint = %request.fingerprint,
                    error = %error,
                    "the passphrase store could not be read"
                );
                None
            }
        };
        match found {
            Some(secret) => {
                self.held = Some(secret);
                let held = self
                    .held
                    .take()
                    .expect("the passphrase was just put into the source");
                Box::pin(async move { PassphraseResponse::Provided(held) })
            }
            // Nobody may be asked: there is no passphrase and no person.
            None => Box::pin(async { PassphraseResponse::Cancelled }),
        }
    }
}

/// The engine's password source of a parallel run: **one** value, **once**.
///
/// The credential is read **before** the connect and handed over here, so the
/// engine never asks anybody.
struct OnePasswordSource {
    /// The credential — `None` when there is none.
    secret: Option<Secret>,
    /// Whether the credential was already given.
    given: bool,
    /// The secret that is being handed over.
    held: Option<Secret>,
}

impl OnePasswordSource {
    /// The source over a credential.
    fn new(secret: Option<Secret>) -> Self {
        Self {
            secret,
            given: false,
            held: None,
        }
    }
}

impl PasswordSource for OnePasswordSource {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        if self.given {
            return Box::pin(async { PasswordResponse::Cancelled });
        }
        self.given = true;
        let Some(secret) = self.secret.take() else {
            return Box::pin(async { PasswordResponse::Cancelled });
        };
        self.held = Some(secret);
        let held = self
            .held
            .as_ref()
            .expect("the secret was just put into the source");
        Box::pin(async move { PasswordResponse::Provided(Password::new(held.expose())) })
    }
}

/// The **hop provider** of a parallel run: the run's own provider, asked for
/// a hop.
///
/// Every hop has its **own** trust decision and its **own** credential — the
/// store and the cache, and **nobody** — exactly as every host of the run
/// has. The keyboard-interactive method is **not** offered: a run asks
/// nobody, and a hop that wants a one-time code fails with a named error
/// instead of a question nobody is there to answer.
struct RunHopProvider {
    /// The run's own provider.
    provider: Arc<dyn RunProvider>,
}

impl RunHopProvider {
    /// The adapter over the run's provider.
    fn new(provider: Arc<dyn RunProvider>) -> Self {
        Self { provider }
    }
}

impl crate::chain::HopProvider for RunHopProvider {
    fn hop(&self, hop: &ResolvedHost) -> crate::chain::Hop {
        let seams = self.provider.seams(hop);
        crate::chain::Hop {
            host_key: seams.host_key,
            passwords: seams.passwords,
            kbdint: None,
            passphrases: seams.passphrases,
            agent_forward: seams.agent_forward,
            agent_add: seams.agent_add,
            add_keys: seams.add_keys,
            outcome: None,
        }
    }
}

/// The failure of a **chain**, as the row's error.
///
/// The hop's own name is on the message: a chain of three that fails at the
/// second one is a different thing to fix than a chain that fails at the
/// target.
fn chain_failure(alias: &str, error: ConnectError) -> RunError {
    match error {
        ConnectError::HostKey {
            reason: emuterra_sshcore::HostKeyRejection::Changed,
            ..
        } => RunError::new(
            RunErrorKind::HostKey,
            format!("HOST KEY CHANGED for `{alias}` — this can be an attack; nothing was run"),
        ),
        ConnectError::HostKey { .. } => RunError::new(
            RunErrorKind::HostKey,
            format!("host key not trusted — `emt known-hosts add {alias}`"),
        ),
        ConnectError::Auth { detail } => RunError::new(
            RunErrorKind::Authentication,
            format!("the credentials of `{alias}` were refused: {detail}"),
        ),
        ConnectError::IdentityMissing(path) => RunError::new(
            RunErrorKind::MissingCredential,
            format!(
                "the identity file of `{alias}` is not there: {}",
                path.display()
            ),
        ),
        ConnectError::Hop { hop, detail } => RunError::new(
            RunErrorKind::Connection,
            format!("the hop `{hop}` of `{alias}` failed: {detail}"),
        ),
        ConnectError::Transport(detail) => RunError::new(
            RunErrorKind::Connection,
            format!("`{alias}` could not be reached: {detail}"),
        ),
        ConnectError::Deadline => RunError::new(
            RunErrorKind::Connection,
            format!("`{alias}` did not come up in time"),
        ),
        ConnectError::Runtime(detail) | ConnectError::RuntimeThread(detail) => {
            RunError::new(RunErrorKind::Other, detail)
        }
    }
}

/// The failure of a connect, as the row's error.
///
/// ## The sentences name the command that fixes them
///
/// A row that says "authentication failed" sends the reader nowhere. A row
/// that says "host key not trusted — `emt known-hosts add web-1`" sends
/// them to the right place.
fn connect_failure(alias: &str, failure: ConnectFailure) -> RunError {
    match failure {
        ConnectFailure::Ssh(SshError::HostKeyRejected(
            emuterra_sshcore::HostKeyRejection::Changed,
        )) => RunError::new(
            RunErrorKind::HostKey,
            format!("HOST KEY CHANGED for `{alias}` — this can be an attack; nothing was run"),
        ),
        ConnectFailure::Ssh(SshError::HostKeyRejected(_)) => RunError::new(
            RunErrorKind::HostKey,
            format!("host key not trusted — `emt known-hosts add {alias}`"),
        ),
        ConnectFailure::Ssh(SshError::PasswordUnavailable) => RunError::new(
            RunErrorKind::MissingCredential,
            format!("no password is saved for `{alias}` — `emt secret set {alias}`"),
        ),
        ConnectFailure::Ssh(SshError::PasswordRefused)
        | ConnectFailure::Ssh(SshError::AuthFailed { .. })
        | ConnectFailure::Ssh(SshError::AuthExhausted) => RunError::new(
            RunErrorKind::Authentication,
            format!("the credentials of `{alias}` were refused"),
        ),
        ConnectFailure::Ssh(SshError::Connect { .. })
        | ConnectFailure::Ssh(SshError::Disconnected(_)) => RunError::new(
            RunErrorKind::Connection,
            format!("`{alias}` could not be reached"),
        ),
        ConnectFailure::IdentityMissing(path) => RunError::new(
            RunErrorKind::MissingCredential,
            format!(
                "the identity file of `{alias}` is not there: {}",
                path.display()
            ),
        ),
        ConnectFailure::Ssh(error) => RunError::new(RunErrorKind::Other, error.to_string()),
        ConnectFailure::Other(detail) => RunError::new(RunErrorKind::Other, detail),
    }
}

/// The refusal of a target, as the row's error.
fn target_error(alias: &str, error: TargetError) -> RunError {
    let kind = match error {
        TargetError::Unsupported { .. } => RunErrorKind::Other,
        TargetError::ForwardsNotStarted { .. } => RunErrorKind::Other,
        TargetError::Chain(_) => RunErrorKind::Other,
        TargetError::Connect(_) => RunErrorKind::Connection,
    };
    RunError::new(kind, format!("`{alias}` is refused: {error}"))
}
