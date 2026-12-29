//! The tunnels' **SSH side** — one connection per host.
//!
//! ## What this module is
//!
//! The tunnels crate (`emuterra-tunnels`) is **sans-IO**: it holds the model,
//! the state machine, the pump and the three forwards, and every forward asks
//! a **door** to open its channels — [`emuterra_tunnels::ChannelOpener`] for
//! `-L` and `-D`, [`emuterra_tunnels::RemoteForwarder`] for `-R`. This module
//! is the **SSH implementation of those doors**, and it is here — and not in
//! the tunnels crate — because the SSH stack, the resolution, the host-key
//! verifier and the credential store are the core's business.
//!
//! ## The three rules, and each of them is a decision
//!
//! 1. **One connection per host.** The registry is keyed by the **resolved**
//!    `(host, port, user)` — the *resolved* triple and not the alias, because
//!    two aliases that name the same machine are one host and must not
//!    authenticate twice. Five tunnels to one host open **one** connection,
//!    and a tunnel to a second host opens a second one.
//! 2. **The tunnels' connections are their own.** The terminal's session
//!    keeps its own connection, and the tunnels' registry opens its
//!    connections through the **same** [`crate::target::open_target`]
//!    resolution, the **same** host-key verifier and the **same** credential
//!    store — so a tunnel's host may sit behind a `ProxyJump` chain and its
//!    host key is checked exactly like the terminal's.
//! 3. **A failure is classified.** A refused password and a changed host key
//!    are **permanent** — retrying them every five minutes locks accounts —
//!    and a dropped connection is **transient**. The classification is the
//!    tunnels crate's own [`FailureKind`], and this module never invents a
//!    second one.
//!
//! ## Why the connections live on **one runtime**
//!
//! A `russh` connection is serviced by the tasks of the runtime that opened
//! it, so a connection that is opened on a runtime nobody keeps is a
//! connection that stops answering with no error anywhere. The registry
//! therefore **owns** a runtime ([`Registry::runtime`]) and every connection
//! in it is opened there — one runtime for all of the tunnels, and not a
//! parked thread per connection.
//!
//! ## What the module does **not** do
//!
//! It does not bind a socket, it does not open a listener, it does not read a
//! clock and it does not keep a tunnel's state: the listener is the
//! runtime's, the clock is the retry rule's and the state is the manager's.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::task::{Context, Poll};

use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::sync_session::{ChannelStream, SyncSession};
use emuterra_sshcore::{Connection, ForwardedChannel, SshError};
use emuterra_tunnels::{
    AsyncRead, AsyncWrite, BoxFuture, ChannelOpener, FailureKind, Inbound, InboundQueue,
    RemoteForwarder, Stream,
};

use crate::chain::Hop;
use crate::connect::{open_raw_connection, open_raw_connection_over, ConnectError, ConnectOptions};
use crate::password::PasswordSaveReport;
use crate::target::{
    hop_legacy_algorithms, prepare_target, ConfigForwards, ConnectTarget, Prepared, TargetProvider,
    TargetResolver,
};

// ---------------------------------------------------------------------------
// The key of a shared connection
// ---------------------------------------------------------------------------

/// The **resolved** identity of a host: the thing two tunnels share.
///
/// ## Why the resolved triple and not the alias
///
/// Two aliases that name the same machine are **one** host: a person may
/// have written `web-1` and `web-1.example` for the same server, and the
/// tunnels to them must not authenticate twice. The alias is a *name*; the
/// resolved `(host, port, user)` is the *machine*, and the machine is what
/// the connection is to.
///
/// The **port** and the **user** are part of it because they are part of the
/// machine's identity: a second port is a second service, and a second user
/// is a second identity — the credential store is keyed by user, host and
/// port, and a registry that ignored the user would share a connection
/// between two accounts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostKey {
    host: String,
    port: u16,
    user: String,
    identity: Vec<String>,
    chain: Vec<String>,
}

impl HostKey {
    /// The key of a host, given its three facts.
    pub fn new(host: impl Into<String>, port: u16, user: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port,
            user: user.into(),
            identity: Vec::new(),
            chain: Vec::new(),
        }
    }

    /// The key of a **resolved** host.
    pub fn of(resolved: &ResolvedHost) -> Self {
        Self::of_chain(std::slice::from_ref(resolved))
    }

    /// The key of the complete resolved chain and its authentication identity.
    pub fn of_chain(chain: &[ResolvedHost]) -> Self {
        let Some(target) = chain.last() else {
            return Self::new(String::new(), 22, String::new());
        };
        let identity = chain
            .iter()
            .map(|hop| {
                format!(
                    "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{}",
                    hop.identity_files,
                    hop.identities_only,
                    hop.auth,
                    hop.kbd_interactive_order,
                    hop.forward_agent,
                    hop.add_keys_to_agent,
                    hop.compression
                )
            })
            .collect();
        let chain = chain
            .iter()
            .map(|hop| format!("{}:{}@{}", hop.user, hop.port, hop.hostname))
            .collect();
        Self {
            host: target.hostname.clone(),
            port: target.port,
            user: target.user.clone(),
            identity,
            chain,
        }
    }

    /// The host — the address that was dialled.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port that was dialled.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The user that was dialled as.
    pub fn user(&self) -> &str {
        &self.user
    }
}

// ---------------------------------------------------------------------------
// The failure of a tunnel
// ---------------------------------------------------------------------------

/// Why a tunnel could not use its connection.
///
/// The **kind** is the tunnels crate's own [`FailureKind`] and not a second
/// enum: the retry rule reads that enum, and a classification that existed
/// in two places would be two answers to "may this be tried again".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelFailure {
    kind: FailureKind,
    reason: String,
}

impl TunnelFailure {
    /// A failure that will not get better by itself: a refused password, a
    /// changed host key, a configuration this build refuses.
    pub fn permanent(reason: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Permanent,
            reason: reason.into(),
        }
    }

    /// A failure that may be worth another attempt: a dropped connection, a
    /// refused TCP connect, a timeout.
    pub fn transient(reason: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Transient,
            reason: reason.into(),
        }
    }

    /// The classification.
    pub fn kind(&self) -> FailureKind {
        self.kind
    }

    /// The sentence a person reads.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Whether the failure may be retried at all.
    pub fn may_be_retried(&self) -> bool {
        self.kind.may_be_retried()
    }
}

impl fmt::Display for TunnelFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for TunnelFailure {}

/// The classification of a **connect** failure.
///
/// ## Why the two variants are the two answers
///
/// A refused password and a changed host key will be refused again, and a
/// program that retries them locks accounts. Everything else — a refused TCP
/// connect, a timeout, a broken pipe — is worth another attempt.
///
/// The **host key** is permanent for the same reason as the password: it is
/// a *decision* about the machine, and the decision has to be made by a
/// person.
fn classify(error: &ConnectError) -> FailureKind {
    match error {
        ConnectError::Auth { .. } | ConnectError::HostKey { .. } => FailureKind::Permanent,
        _ => FailureKind::Transient,
    }
}

/// Whether an error says that the **connection** is gone.
///
/// A channel that could not be opened is not always a dropped connection: a
/// server may refuse one channel and keep the session. The two are told apart
/// by the error itself, because the answer decides whether the registry
/// forgets the connection (and the next tunnel dials again) or keeps it.
fn is_a_dropped_connection(error: &SshError) -> bool {
    matches!(error, SshError::Disconnected(_) | SshError::Send)
}

// ---------------------------------------------------------------------------
// The runtime the connections live on
// ---------------------------------------------------------------------------

/// The runtime the registry's connections live on.
///
/// ## Why it is built here and not borrowed
///
/// A `russh` connection is serviced by the tasks of the runtime that opened
/// it. A runtime that is dropped takes those tasks with it, and the
/// connection then stops answering **with no error anywhere** — the failure
/// mode the `SyncSession` header warns about. So the registry owns the
/// runtime, and the runtime outlives every connection in it.
///
/// ## Why it may live on a thread of its own
///
/// A runtime cannot be built **inside** another runtime — the call panics —
/// and the registry may be built by a caller that is already inside one
/// (the window's runtime, for instance). In that case the runtime is built
/// on a thread of its own, and that thread parks: the runtime stays alive
/// for as long as the process runs, and the registry holds only its handle.
struct Runtime {
    handle: tokio::runtime::Handle,
    /// The runtime itself, when this process built it. `None` when it was
    /// built on a thread of its own.
    /// The runtime itself, when this process built it. The field is never
    /// **read**: it is held for its `Drop`, and dropping a runtime drops the
    /// tasks it drives — the connections with them.
    _owned: Option<tokio::runtime::Runtime>,
}

/// How long the runtime's own thread has to answer.
///
/// The thread builds a runtime and hands the handle over; a thread that
/// never answers is a thread that is stuck, and a **stuck** thread must not
/// park the caller forever. The bound is the same 30 s the forwards use for
/// their own reports.
const RUNTIME_ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The handle the runtime's thread hands over, within a bound.
///
/// The wait is **bounded**: a thread that never answers is an error with a
/// sentence in it, not a caller that waits forever. The unit test below
/// proves the bound with a channel that nobody ever answers.
fn handle_within(
    receiver: std::sync::mpsc::Receiver<Result<tokio::runtime::Handle, String>>,
    bound: std::time::Duration,
) -> io::Result<tokio::runtime::Handle> {
    match receiver.recv_timeout(bound) {
        Ok(answer) => answer.map_err(io::Error::other),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(io::Error::other(format!(
            "the tunnel runtime's thread did not answer within {} s",
            bound.as_secs()
        ))),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Err(io::Error::other("the tunnel runtime's thread is gone"))
        }
    }
}

impl Runtime {
    /// The runtime, built where it can be built.
    fn build() -> io::Result<Self> {
        let builder = || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|error| io::Error::other(error.to_string()))
        };

        if tokio::runtime::Handle::try_current().is_ok() {
            // Inside a runtime: the runtime is built on a thread of its own.
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("emuterra-tunnel-runtime".into())
                .spawn(move || {
                    let runtime = match builder() {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            let _ = sender.send(Err(error.to_string()));
                            return;
                        }
                    };
                    let _ = sender.send(Ok(runtime.handle().clone()));
                    // The runtime lives as long as this thread does, and the
                    // thread parks for as long as the process runs.
                    runtime.block_on(std::future::pending::<()>());
                })
                .map_err(|error| io::Error::other(error.to_string()))?;
            let handle = handle_within(receiver, RUNTIME_ANSWER_TIMEOUT)?;
            Ok(Runtime {
                handle,
                _owned: None,
            })
        } else {
            let runtime = builder()?;
            let handle = runtime.handle().clone();
            Ok(Runtime {
                handle,
                _owned: Some(runtime),
            })
        }
    }

    /// Runs a task on the runtime and hands back its **handle**.
    ///
    /// The handle is what a caller needs to **stop** the task: a tunnel's
    /// forward is a task, and stopping the tunnel is aborting it (the
    /// listener and the channels go with it).
    fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle.spawn(future)
    }
}

// ---------------------------------------------------------------------------
// The registry
// ---------------------------------------------------------------------------

/// One host's connection — and the connections of the hops it sits behind.
struct SharedHost {
    /// The connection to the host itself.
    connection: Arc<Connection>,
    /// The connections of the **hops** — kept alive because the host's bytes
    /// travel through their channels.
    #[allow(dead_code)]
    hops: Vec<Arc<Connection>>,
    persist: Option<std::time::Duration>,
}

/// A user-held lease on a pooled host connection.
#[derive(Clone)]
pub struct HostLease {
    shared: Arc<SharedHost>,
}

impl std::fmt::Debug for HostLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("HostLease { .. }")
    }
}

impl HostLease {
    fn new(shared: Arc<SharedHost>) -> Self {
        Self { shared }
    }

    /// The authenticated SSH connection held by this lease.
    pub fn connection(&self) -> &Arc<Connection> {
        &self.shared.connection
    }
}

impl Drop for HostLease {
    fn drop(&mut self) {
        if Arc::strong_count(&self.shared) != 1 {
            return;
        }
        let Some(persist) = self.shared.persist else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new()
            .name("emuterra-control-persist".into())
            .spawn(move || {
                std::thread::sleep(persist);
                drop(shared);
            });
    }
}

/// A host's place in the registry: its connection, once there is one.
type Slot = Arc<tokio::sync::Mutex<std::sync::Weak<SharedHost>>>;

/// The registry: the map from a host to its connection.
struct Registry {
    runtime: Runtime,
    resolver: Arc<dyn TargetResolver>,
    provider: Arc<dyn TargetProvider>,
    max_depth: usize,
    /// One lock per host, so a connect holds back the callers of its own host
    /// only. The map's lock is held for the look-up alone.
    hosts: std::sync::Mutex<HashMap<HostKey, Slot>>,
    /// What was done with the passwords of the tunnels' connections.
    ///
    /// ## Why the registry keeps them
    ///
    /// Because the tunnels' passwords are written down **on the connect
    /// worker** — inside [`Registry::open`], where the hop connected — and a
    /// store that refused the write has to be said out loud to the person who
    /// ticked *Remember the password*. The verdict lives on the
    /// [`crate::password::PasswordOutcome`] handle, and the handle is the
    /// provider's; the registry takes the verdict **from** it and keeps it
    /// where a front end can read it — the same channel the terminal's
    /// session uses (`Opened::password_reports`).
    ///
    /// It carries the target, the store's name and the store's reason, and
    /// **never** the secret.
    reports: std::sync::Mutex<Vec<PasswordSaveReport>>,
}

impl Registry {
    async fn connection(
        self: &Arc<Self>,
        target: &ConnectTarget,
    ) -> Result<(HostKey, HostLease), TunnelFailure> {
        let registry = Arc::clone(self);
        let target = target.clone();
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result = registry.connection_on_runtime(&target).await;
            let _ = reply.send(result);
        });
        answer.await.map_err(|_| {
            TunnelFailure::transient("the shared connection runtime ended while connecting")
        })?
    }

    /// Resolves or opens a host connection on the runtime that owns russh.
    async fn connection_on_runtime(
        &self,
        target: &ConnectTarget,
    ) -> Result<(HostKey, HostLease), TunnelFailure> {
        let prepared = prepare_target(
            target,
            self.resolver.as_ref(),
            self.max_depth,
            ConfigForwards::Ignore,
        )
        .map_err(|error| TunnelFailure::permanent(error.to_string()))?;
        let key = HostKey::of_chain(&prepared.chain);

        let slot = Arc::clone(self.slots().entry(key.clone()).or_default());
        let mut connected = slot.lock().await;
        if let Some(existing) = connected.upgrade() {
            return Ok((key, HostLease::new(existing)));
        }
        match self.open(target, &prepared).await {
            Ok(shared) => {
                *connected = Arc::downgrade(&shared);
                Ok((key, HostLease::new(shared)))
            }
            Err(failure) => {
                drop(connected);
                self.discard(&key, slot);
                Err(failure)
            }
        }
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<HostKey, Slot>> {
        self.hosts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Removes the entry of a connect that failed, unless another caller is
    /// waiting on it.
    fn discard(&self, key: &HostKey, slot: Slot) {
        let mut hosts = self.slots();
        // Two owners: the map and this caller.
        if Arc::strong_count(&slot) == 2
            && hosts.get(key).is_some_and(|kept| Arc::ptr_eq(kept, &slot))
        {
            hosts.remove(key);
        }
    }

    /// Opens the connection of a prepared target — through its chain when it
    /// has one.
    async fn open(
        &self,
        target: &ConnectTarget,
        prepared: &Prepared,
    ) -> Result<Arc<SharedHost>, TunnelFailure> {
        let chain = &prepared.chain;
        if chain.is_empty() {
            return Err(TunnelFailure::permanent(
                "the chain is empty: there is no host to connect to",
            ));
        }
        let last = chain.len() - 1;
        let mut hops: Vec<Arc<Connection>> = Vec::new();
        let mut stream: Option<Box<dyn emuterra_sshcore::HopStream>> = None;

        for (index, hop) in chain.iter().enumerate() {
            // **Every hop has its own** host-key verifier and its own password
            // source: the provider is asked for each of them, and the target's
            // own policy travels with the request — the same rule the
            // terminal's chain follows.
            let parts: Hop = self.provider.hop(target, hop);
            let options = ConnectOptions {
                passphrases: parts.passphrases,
                agent_forward: parts.agent_forward,
                agent_add: parts.agent_add,
                add_keys: parts.add_keys,
                legacy_algorithms: hop_legacy_algorithms(
                    self.provider.as_ref(),
                    target,
                    hop,
                    index == last,
                ),
                // The provider is the front end's: the window continues past a
                // config key that is not on the disk, the CLI does not. A tunnel
                // opens the host's connection by the host's own rule.
                missing_identity_is_fatal: self.provider.missing_identity_is_fatal(),
                max_auth_attempts: self.provider.max_auth_attempts(),
                connect_timeout: self.provider.connect_timeout(),
            };
            let opened = match stream.take() {
                Some(stream) => {
                    open_raw_connection_over(
                        hop,
                        stream,
                        parts.passwords,
                        parts.host_key,
                        parts.kbdint,
                        options,
                    )
                    .await
                }
                None => {
                    open_raw_connection(hop, parts.passwords, parts.host_key, parts.kbdint, options)
                        .await
                }
            };
            let connection = match opened {
                Ok(connection) => connection,
                Err(error) => {
                    if let Some(outcome) = &parts.outcome {
                        outcome.failed();
                    }
                    return Err(TunnelFailure {
                        kind: classify(&error),
                        reason: error.to_string(),
                    });
                }
            };
            if let Some(outcome) = &parts.outcome {
                outcome.connected();
                // **The verdict, kept where the front end can read it.** The
                // tunnel's password is committed on this worker, and a store
                // that refused the write must not be silent: the person
                // ticked *Remember the password* and the answer has to say
                // that it was not kept.
                let reports = outcome.save_reports();
                if !reports.is_empty() {
                    self.reports
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .extend(reports);
                }
            }

            if index < last {
                let next = &chain[index + 1];
                let next_stream = connection
                    .open_direct_tcpip_stream(&next.hostname, next.port)
                    .await
                    .map_err(|error| TunnelFailure::transient(error.to_string()))?;
                hops.push(Arc::new(connection));
                stream = Some(next_stream);
                continue;
            }

            return Ok(Arc::new(SharedHost {
                connection: Arc::new(connection),
                hops,
                persist: chain
                    .last()
                    .and_then(|host| host.control_persist_seconds)
                    .map(std::time::Duration::from_secs),
            }));
        }

        Err(TunnelFailure::permanent(
            "the chain is empty: there is no host to connect to",
        ))
    }

    /// Forgets a host's connection — the next tunnel to it dials again.
    fn forget(&self, key: &HostKey) {
        let mut hosts = self.slots();
        // A slot that is being dialled stays: that connection is a new one.
        if hosts.get(key).is_some_and(|slot| slot.try_lock().is_ok()) {
            hosts.remove(key);
        }
    }
}

/// The **registry of the tunnels' connections** — one connection per host.
///
/// ## What it is
///
/// A map from the **resolved** `(host, port, user)` to one authenticated
/// connection, opened through the **same** resolution, the **same** host-key
/// verifier and the **same** credential store the terminal's session uses.
/// Five tunnels to one host authenticate **once**; a tunnel to a second host
/// authenticates again.
///
/// ## What it owns
///
/// The **runtime** the connections live on. It is the registry's own, and
/// every connection in it was opened there — one runtime for all of the
/// tunnels, and not a parked thread per connection.
///
/// ## What it does not own
///
/// The tunnels' **state**, the **retry** and the **listener**. The registry
/// answers one question: *which connection does this host have?*
pub struct HostConnections {
    registry: Arc<Registry>,
}

impl HostConnections {
    /// The registry, over a resolver and a provider.
    ///
    /// The **resolver** and the **provider** are the caller's own — the
    /// window's and the CLI's — so the host key and the password follow the
    /// same rules the terminal's session follows.
    pub fn new(
        resolver: Arc<dyn TargetResolver>,
        provider: Arc<dyn TargetProvider>,
    ) -> io::Result<Self> {
        Ok(Self {
            registry: Arc::new(Registry {
                runtime: Runtime::build()?,
                resolver,
                provider,
                max_depth: crate::chain::default_jump_max_depth(),
                hosts: std::sync::Mutex::new(HashMap::new()),
                reports: std::sync::Mutex::new(Vec::new()),
            }),
        })
    }

    /// The connection of `target` — the **shared** one.
    pub async fn connection(&self, target: &ConnectTarget) -> Result<HostLease, TunnelFailure> {
        self.registry
            .connection(target)
            .await
            .map(|(_, lease)| lease)
    }

    /// Opens a terminal channel on this registry's authenticated connection.
    /// The channel and its session driver are created on the runtime that owns
    /// russh, while the returned synchronous session can be used by the UI.
    pub async fn open_terminal_session(
        &self,
        target: &ConnectTarget,
        window: crate::connect::WindowSize,
    ) -> Result<SyncSession, TunnelFailure> {
        let (key, shared) = self.registry.connection(target).await?;
        let connection = Arc::clone(shared.connection());
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.registry.runtime.spawn(async move {
            let opened = async {
                let channel = connection.open_session().await?;
                let ssh_window = emuterra_sshcore::WindowSize::new(window.cols, window.rows);
                channel
                    .request_pty(&emuterra_sshcore::PtyRequest::new(
                        "xterm-256color",
                        ssh_window,
                    ))
                    .await?;
                channel.shell().await?;
                Ok::<_, SshError>(
                    SyncSession::on_current_runtime_with_shared_channel_and_lease(
                        channel,
                        connection,
                        Arc::new(shared),
                    ),
                )
            }
            .await;
            let _ = reply.send(opened);
        });
        match answer.await {
            Ok(Ok(session)) => Ok(session),
            Ok(Err(error)) => {
                if is_a_dropped_connection(&error) {
                    self.registry.forget(&key);
                }
                Err(TunnelFailure::transient(error.to_string()))
            }
            Err(_) => Err(TunnelFailure::transient(
                "the shared connection runtime ended while opening a terminal channel",
            )),
        }
    }

    /// Opens the terminal and returns the same metadata as the ordinary connect path.
    pub async fn open_terminal_target(
        &self,
        target: &ConnectTarget,
        window: crate::connect::WindowSize,
    ) -> Result<crate::Opened, TunnelFailure> {
        let prepared = prepare_target(
            target,
            self.registry.resolver.as_ref(),
            self.registry.max_depth,
            ConfigForwards::Start,
        )
        .map_err(|error| TunnelFailure::permanent(error.to_string()))?;
        let session = self.open_terminal_session(target, window).await?;
        Ok(crate::Opened {
            session,
            chain: crate::chain::chain_names(&prepared.chain),
            password_reports: self.password_reports(),
            forwards: prepared.forwards,
        })
    }

    /// The **door** a local forward (`-L`) and a SOCKS5 proxy (`-D`) open
    /// their channels through.
    pub fn opener(&self, target: ConnectTarget) -> SshOpener {
        SshOpener {
            registry: Arc::clone(&self.registry),
            target,
            lease: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    /// The **door** a remote forward (`-R`) asks the server to listen through.
    pub fn forwarder(&self, target: ConnectTarget) -> SshForwarder {
        SshForwarder {
            registry: Arc::clone(&self.registry),
            target,
        }
    }

    /// What was done with the passwords of the tunnels' connections —
    /// taken once, so that a sentence is not said twice.
    ///
    /// ## Why the tunnels need their own door
    ///
    /// Because a tunnel's connection is opened **by the tunnels' own driver**
    /// and not by the terminal's session: the report of the session's connect
    /// (`Opened::password_reports`) says nothing about a tunnel's, and a
    /// tunnel's password that was not stored is exactly as much news as the
    /// session's. The front ends read this and say it the way they say the
    /// session's — one rule for both.
    pub fn password_reports(&self) -> Vec<PasswordSaveReport> {
        std::mem::take(
            &mut *self
                .registry
                .reports
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    /// How many hosts are connected.
    pub async fn hosts(&self) -> usize {
        let mut hosts = self.registry.slots();
        let mut connected = 0;
        hosts.retain(|_, slot| {
            let Ok(host) = slot.try_lock() else {
                return true;
            };
            let live = host.strong_count() > 0;
            connected += usize::from(live);
            live || Arc::strong_count(slot) > 1
        });
        connected
    }

    /// Forgets a host's connection — the next tunnel to it dials again.
    ///
    /// It is what a **dropped** connection needs: a connection that is gone
    /// is not a connection the next tunnel may use, and a registry that kept
    /// it would hand every later tunnel a dead connection.
    pub async fn forget(&self, key: &HostKey) {
        self.registry.forget(key);
    }

    /// Runs a task on the runtime **the connections live on**.
    ///
    /// ## Why a task of the tunnels belongs here
    ///
    /// A `russh` connection is serviced by the tasks of the runtime that
    /// opened it, and a `tokio` socket belongs to the reactor of the runtime
    /// that **bound** it: a forward that accepted on another runtime is a
    /// forward that panics on its first accept, and a connection used from
    /// another runtime stops answering with no error anywhere.
    ///
    /// So the tunnel runtime runs its forwards **here** — on the one runtime
    /// the registry owns — and not on the caller's.
    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.registry.runtime.spawn(future)
    }
}

// ---------------------------------------------------------------------------
// The door for a local forward and a SOCKS5 proxy
// ---------------------------------------------------------------------------

/// The **door** a forward opens its channels through — over SSH.
///
/// It is the [`emuterra_tunnels::ChannelOpener`] of the `direct-tcpip`
/// channel: where the channel goes, **who** is asking and the stream the
/// channel is.
#[derive(Clone)]
pub struct SshOpener {
    registry: Arc<Registry>,
    target: ConnectTarget,
    lease: Arc<tokio::sync::Mutex<Option<HostLease>>>,
}

impl SshOpener {
    /// The target this door opens the channels for.
    pub fn target(&self) -> &ConnectTarget {
        &self.target
    }

    /// Opens a channel to `host:port` on behalf of `originator`.
    ///
    /// The **failure** is the tunnels crate's own classification: a channel
    /// that could not be opened because the connection is gone is
    /// **transient**, and the connection is then forgotten — the next tunnel
    /// dials again instead of using a dead one.
    pub async fn open_channel(
        &self,
        host: &str,
        port: u16,
        originator: SocketAddr,
    ) -> Result<SshChannel, TunnelFailure> {
        let (key, shared) = self.registry.connection(&self.target).await?;
        *self.lease.lock().await = Some(shared.clone());
        let connection = Arc::clone(shared.connection());
        let host = host.to_string();
        let (reply, answer) = tokio::sync::oneshot::channel();
        // The channel is opened **on the registry's runtime**: the connection
        // lives there, and a channel opened from another runtime would be
        // driven by a runtime that does not own the connection.
        self.registry.runtime.spawn(async move {
            let opened = connection
                .open_direct_tcpip_from(&host, port, originator)
                .await;
            let _ = reply.send(opened);
        });
        match answer.await {
            Ok(Ok(stream)) => Ok(SshChannel::with_lease(stream, Arc::new(shared))),
            Ok(Err(error)) => {
                if is_a_dropped_connection(&error) {
                    self.registry.forget(&key);
                    *self.lease.lock().await = None;
                }
                Err(TunnelFailure::transient(error.to_string()))
            }
            Err(_) => Err(TunnelFailure::transient(
                "the tunnel's runtime is gone: the connection cannot be used",
            )),
        }
    }
}

impl ChannelOpener for SshOpener {
    /// The stream a `direct-tcpip` channel is.
    type Channel = SshChannel;

    fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> impl Future<Output = io::Result<Self::Channel>> + Send + 'a {
        let opener = self.clone();
        let host = host.to_string();
        async move {
            opener
                .open_channel(&host, port, originator)
                .await
                .map_err(|failure| io::Error::other(failure.reason().to_string()))
        }
    }
}

// ---------------------------------------------------------------------------
// The door for a remote forward
// ---------------------------------------------------------------------------

/// The **door** a remote forward (`-R`) asks the server to listen through.
///
/// It is the [`emuterra_tunnels::RemoteForwarder`] of the `tcpip-forward`
/// request: the server listens, the channels it hands over arrive in the
/// inbox, and the forward is cancelled on the server when it ends.
#[derive(Clone)]
pub struct SshForwarder {
    registry: Arc<Registry>,
    target: ConnectTarget,
}

impl SshForwarder {
    /// The target this door asks the server to listen for.
    pub fn target(&self) -> &ConnectTarget {
        &self.target
    }
}

impl RemoteForwarder for SshForwarder {
    /// The queue the inbound channels arrive in.
    type Inbox = SshInbox;

    fn listen(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<(u16, Self::Inbox)>> {
        let forwarder = self.clone();
        let bind = bind.to_string();
        Box::pin(async move {
            let shared = forwarder
                .registry
                .connection(&forwarder.target)
                .await
                .map_err(|failure| io::Error::other(failure.reason().to_string()))?
                .1;
            let connection = Arc::clone(shared.connection());
            let (reply, answer) = tokio::sync::oneshot::channel();
            let asked = Arc::clone(&connection);
            let asked_bind = bind.clone();
            forwarder.registry.runtime.spawn(async move {
                let chosen = asked.tcpip_forward(&asked_bind, port).await;
                let _ = reply.send(chosen);
            });
            let chosen = match answer.await {
                Ok(Ok(chosen)) => chosen,
                Ok(Err(error)) => return Err(io::Error::other(error.to_string())),
                Err(_) => {
                    return Err(io::Error::other(
                        "the tunnel's runtime is gone: the server cannot be asked to listen",
                    ))
                }
            };
            // The queue of the forward's channels is taken **once**: a second
            // consumer would steal half of the channels from the first.
            let receiver = connection
                .forward_receiver(&bind, chosen)
                .ok_or_else(|| io::Error::other("the forward's queue was taken already"))?;
            Ok((chosen, SshInbox::new(bind, chosen, receiver, shared)))
        })
    }

    fn cancel(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<()>> {
        let forwarder = self.clone();
        let bind = bind.to_string();
        Box::pin(async move {
            let shared = forwarder
                .registry
                .connection(&forwarder.target)
                .await
                .map_err(|failure| io::Error::other(failure.reason().to_string()))?
                .1;
            let connection = Arc::clone(shared.connection());
            let (reply, answer) = tokio::sync::oneshot::channel();
            forwarder.registry.runtime.spawn(async move {
                let cancelled = connection.cancel_tcpip_forward(&bind, port).await;
                let _ = reply.send(cancelled);
            });
            match answer.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(io::Error::other(error.to_string())),
                Err(_) => Err(io::Error::other(
                    "the tunnel's runtime is gone: the forward cannot be cancelled",
                )),
            }
        })
    }
}

/// The queue the **inbound** channels of a remote forward arrive in.
///
/// ## Why the queue is polled and not awaited
///
/// The tunnels crate's [`InboundQueue`] is **polled**: the forward keeps the
/// queue across its polls, and a queue that were asked for a *future* would
/// have to be borrowed by that future — a future that outlives the borrow.
/// The queue is polled and the waker is taken, which is what the SSH layer's
/// own channel queue does.
///
/// ## Why the address and the port are the **registered** ones
///
/// The channel's own address is the address the **server** says it listened
/// on, and the engine has already compared it with the registered forward: a
/// channel for a forward nobody registered is **refused** by the engine. The
/// address this queue reports is therefore the one the forward was
/// registered under, and the forward's own check
/// ([`emuterra_tunnels::Inbound::belongs_to`]) cannot be talked out of it by
/// a server.
pub struct SshInbox {
    address: String,
    port: u16,
    receiver: std::sync::Mutex<tokio::sync::mpsc::Receiver<ForwardedChannel>>,
    _lease: HostLease,
}

impl SshInbox {
    /// The queue of a forward that was registered under `address` and `port`.
    fn new(
        address: String,
        port: u16,
        receiver: tokio::sync::mpsc::Receiver<ForwardedChannel>,
        lease: HostLease,
    ) -> Self {
        Self {
            address,
            port,
            receiver: std::sync::Mutex::new(receiver),
            _lease: lease,
        }
    }
}

impl InboundQueue for SshInbox {
    /// The stream an inbound channel carries.
    type Channel = SshChannel;

    fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<Inbound<Self::Channel>>> {
        let mut receiver = self
            .receiver
            .lock()
            .expect("the lock of the forward's queue");
        match receiver.poll_recv(cx) {
            Poll::Ready(Some(channel)) => Poll::Ready(Some(Inbound::new(
                self.address.clone(),
                self.port,
                channel.originator,
                SshChannel::new(channel.stream),
            ))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

// ---------------------------------------------------------------------------
// The streams
// ---------------------------------------------------------------------------

/// A `tokio` stream as the tunnels crate's [`Stream`].
///
/// The tunnels crate has **no `tokio`** in its dependencies, so it names its
/// own [`AsyncRead`], [`AsyncWrite`] and [`Stream`] traits — and a trait the
/// crate owns may be implemented for a foreign type later, which is exactly
/// what this is: the SSH channel and the socket the local forward accepts are
/// two `tokio` streams, and the pump does not change because of it.
pub struct TokioStream<S> {
    inner: S,
    _lease: Option<Arc<dyn Send + Sync>>,
}

impl<S> TokioStream<S> {
    /// The stream, wrapped.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            _lease: None,
        }
    }

    fn with_lease(inner: S, lease: Arc<dyn Send + Sync>) -> Self {
        Self {
            inner,
            _lease: Some(lease),
        }
    }

    /// The stream itself.
    pub fn into_inner(self) -> S {
        self.inner
    }
}

impl<S> AsyncRead for TokioStream<S>
where
    S: tokio::io::AsyncRead + Unpin + Send,
{
    async fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> io::Result<usize> {
        tokio::io::AsyncReadExt::read(&mut self.inner, buf).await
    }
}

impl<S> AsyncWrite for TokioStream<S>
where
    S: tokio::io::AsyncWrite + Unpin + Send,
{
    async fn write<'a>(&'a mut self, buf: &'a [u8]) -> io::Result<usize> {
        tokio::io::AsyncWriteExt::write(&mut self.inner, buf).await
    }

    async fn shutdown_write(&mut self) -> io::Result<()> {
        tokio::io::AsyncWriteExt::shutdown(&mut self.inner).await
    }
}

impl<S> Stream for TokioStream<S>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
{
    /// The read half.
    type Reader = TokioReader<S>;
    /// The write half.
    type Writer = TokioWriter<S>;

    fn split(self) -> (Self::Reader, Self::Writer) {
        let (reader, writer) = tokio::io::split(self.inner);
        (TokioReader { inner: reader }, TokioWriter { inner: writer })
    }
}

/// The **read half** of a [`TokioStream`].
pub struct TokioReader<S> {
    inner: tokio::io::ReadHalf<S>,
}

impl<S> AsyncRead for TokioReader<S>
where
    S: tokio::io::AsyncRead + Unpin + Send,
{
    async fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> io::Result<usize> {
        tokio::io::AsyncReadExt::read(&mut self.inner, buf).await
    }
}

/// The **write half** of a [`TokioStream`].
pub struct TokioWriter<S> {
    inner: tokio::io::WriteHalf<S>,
}

impl<S> AsyncWrite for TokioWriter<S>
where
    S: tokio::io::AsyncWrite + Unpin + Send,
{
    async fn write<'a>(&'a mut self, buf: &'a [u8]) -> io::Result<usize> {
        tokio::io::AsyncWriteExt::write(&mut self.inner, buf).await
    }

    async fn shutdown_write(&mut self) -> io::Result<()> {
        tokio::io::AsyncWriteExt::shutdown(&mut self.inner).await
    }
}

/// The stream a `direct-tcpip` channel is.
pub type SshChannel = TokioStream<ChannelStream>;

#[cfg(test)]
mod runtime_tests {
    use super::*;

    /// A runtime's thread that never answers is an **error**, not a wait.
    ///
    /// The wait used to be `recv()`, which waits for ever: a thread that is
    /// stuck parked the caller with it, and the caller is the registry that
    /// every tunnel goes through.
    #[test]
    fn a_runtime_thread_that_does_not_answer_is_an_error_and_not_a_wait() {
        let (sender, receiver) = std::sync::mpsc::channel();
        // The sender is **kept**: the thread is not gone, it is silent.
        let _silent = sender;
        let started = std::time::Instant::now();
        let answer = handle_within(receiver, std::time::Duration::from_millis(50));
        assert!(answer.is_err(), "a thread that does not answer is an error");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the wait is bounded: {:?}",
            started.elapsed()
        );
    }

    /// A runtime's thread that is **gone** is an error with its own sentence.
    #[test]
    fn a_runtime_thread_that_is_gone_is_an_error() {
        let (sender, receiver) = std::sync::mpsc::channel();
        drop(sender);
        let answer = handle_within(receiver, std::time::Duration::from_secs(5));
        let error = answer.expect_err("a thread that is gone is an error");
        assert!(
            error.to_string().contains("is gone"),
            "the error names what happened: {error}"
        );
    }
}
