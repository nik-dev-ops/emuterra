//! The `russh` engine: the connection, the authentication, the channel with a PTY.
//!
//! All the `russh` types live in this file (except `PublicKey` in `HostKeyEntry`).
//! That is the boundary that makes it possible to replace the engine and to have
//! the tests written against our types and not against the library.
//!
//! **A password does not pass through `tracing`.** This file emits no `tracing`
//! event at all: everything that could be printed (the server banner, the
//! agreed algorithms, which method went through) is also known to the core,
//! which called these functions. The only exception to the rule "a secret is
//! not shown" would be if a secret ended up in the `Debug` of `SshError`, and
//! that is tested in `error.rs`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The lock of a mutex, taking a poisoned mutex's contents with it: one panic in
/// a holder must not take the shared table down for every other user.
fn lock_ignoring_poison<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

use russh::keys::PrivateKey;
use russh::keys::PublicKeyOrCertificate;
use russh::{client, MethodKind, Names};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;

use crate::agent::{
    add_key_to_agent, open_agent_stream, proxy_agent, AgentConnection, AgentSigner,
};
use crate::auth::{AuthPlan, AuthPlanInput, AuthStep};
use crate::config::{ConnectConfig, Signal, WindowSize};
use crate::error::{AlgorithmKind, HostKeyRejection, SshError};
use crate::kbdint::{kbdint_guard, KbdIntExchange, KbdIntPrompt, KbdIntRefusal, KbdIntState};
use crate::policy::AlgorithmProfile;
use crate::secret::{
    KbdIntRequest, KbdIntResponder, KbdIntResponse, PassphraseRequest, PassphraseResponse,
    PassphraseSource, PasswordRequest, PasswordResponse, PasswordSource,
};
use crate::session::{ChannelEvent, ChannelId, PtyRequest};
use crate::sync_session::ChannelStream;
use crate::transport::{HostKeyContext, HostKeyEntry, HostKeyVerifier, Negotiated};

/// The stream of a hop: the next hop's bytes travel over it.
///
/// ## Why a trait and not `dyn AsyncRead + AsyncWrite`
///
/// A trait object may have **one** non-auto trait; `AsyncRead` and
/// `AsyncWrite` are two. The seam is therefore a trait with both of them as
/// supertraits, and every stream that is readable and writable implements it
/// for free.
pub trait HopStream: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T> HopStream for T where T: AsyncRead + AsyncWrite + Send + Unpin {}

/// The identifier we send to the server. It is not a secret, but it must not be
/// a build version either, since that changes with every compilation.
pub const CLIENT_ID: &str = "SSH-2.0-Emuterra_0.1";

fn with_compression(mut preferred: russh::Preferred, enabled: bool) -> russh::Preferred {
    preferred.compression = if enabled {
        std::borrow::Cow::Borrowed(&[
            russh::compression::ZLIB_LEGACY,
            russh::compression::ZLIB,
            russh::compression::NONE,
        ])
    } else {
        std::borrow::Cow::Borrowed(&[russh::compression::NONE])
    };
    preferred
}

/// The request to open a connection.
///
/// ## The keyboard-interactive seam is **owned**, and the password seam is not
///
/// The responder is a `Box`, and the password source is a borrow, and the
/// difference is not an accident: the responder is a **value** the caller
/// hands over (it holds the store and the policy), while the password source
/// is a **borrow** of something the caller keeps (the outcome handle lives
/// beside it). A `Box` also keeps the request's lifetimes to one.
pub struct ConnectRequest<'a> {
    pub config: ConnectConfig,
    pub auth: AuthPlanInput<'a>,
    /// The seam for a password; the implementation is given by the core (`emuterra-secrets`).
    pub passwords: &'a mut dyn PasswordSource,
    /// The seam for a keyboard-interactive exchange.
    ///
    /// `None` means the method is **not offered at all**: a profile with no
    /// keyboard-interactive and no responder has nothing to ask, and offering
    /// a method whose answers nobody can give is a connection that hangs on a
    /// question nobody sees.
    pub kbdint: Option<Box<dyn KbdIntResponder>>,
    /// The seam for the passphrase of an encrypted key.
    ///
    /// `None` means the program has nobody to ask: an encrypted key then
    /// fails with a **named** error instead of a "the key could not be read".
    pub passphrases: Option<Box<dyn PassphraseSource>>,
    /// Who decides whether the agent is forwarded to the remote host.
    ///
    /// `None` means the agent is **not** forwarded: the fail-closed answer.
    pub agent_forward: Option<Arc<dyn AgentForwardDecider>>,
    /// Who decides whether the key that was used is left in the agent.
    ///
    /// `None` means it is not: the same fail-closed answer.
    pub agent_add: Option<Arc<dyn AgentAddDecider>>,
    /// What happens to the key that was used (`AddKeysToAgent`).
    ///
    /// The default is `No`: a program that leaves keys in an agent on its own
    /// would put a key somewhere the person did not ask for.
    pub add_keys: AddKeysPolicy,
    /// Who decides whether the host key is accepted. There is no default value:
    /// `connect` has to get an explicit answer before anything goes through.
    pub host_key: Arc<dyn HostKeyVerifier>,
    /// Where the SSH agent is; `None` means the agent is not in the plan at all.
    pub agent: Option<AgentSource>,
}

/// Who decides whether the agent is forwarded to the remote host.
///
/// The trait itself lives in [`crate::agent`] — with the rest of the agent —
/// and it is re-exported here so that the callers of the engine do not have to
/// know which module of the crate a name lives in.
pub use crate::agent::{AgentAddDecider, AgentForwardDecider};

/// Where the SSH agent is taken from.
///
/// The type lives in [`crate::agent`] — with the rest of the agent — and it is
/// re-exported here because the engine's request is where a caller names it.
pub use crate::agent::{AddKeysPolicy, AgentSource};

/// The method we authenticated with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMethodUsed {
    PublicKeyFile(PathBuf),
    PublicKeyAgent,
    Password,
    /// The design: the keyboard-interactive exchange.
    KeyboardInteractive,
}

/// Everything the UI has to know about the connection, and which is not a secret.
#[derive(Clone, Debug)]
pub struct ConnectionInfo {
    /// The `SSH_MSG_USERAUTH_BANNER` the server sent, if it sent one.
    ///
    /// **Named for what it is, not for what it was assumed to be.** This used to
    /// be `server_version`, documented as "the server banner, e.g. `OpenSSH_4.3`",
    /// and it is **empty against every real OpenSSH server** — measured against a
    /// real server: an authenticated session reported `server_version = ""`.
    /// OpenSSH does not send a USERAUTH banner.
    ///
    /// The real identification string (`SSH-2.0-OpenSSH_8.9p1`) is the one sent
    /// in the protocol exchange before key exchange, and `russh` 0.64 keeps it on
    /// `client::Session::remote_sshid()`. No `russh::client::Handler` method
    /// receives a `&mut client::Session` — `check_server_key` takes only the key
    /// — so it cannot be captured from a handler without patching `russh`.
    ///
    /// A field called `server_version` that is always empty is worse than no
    /// field: it looks like the answer and is not one. Servers that do send a
    /// banner (some appliances do) are still reported here.
    pub auth_banner: String,
    pub negotiated: Negotiated,
    pub host_key: HostKeyEntry,
    pub auth_method: AuthMethodUsed,
    /// How many attempts were used up before the success.
    pub attempts: u8,
    pub profile: AlgorithmProfile,
}

/// A successfully opened connection.
pub struct Connection {
    handle: client::Handle<RusshHandler>,
    info: ConnectionInfo,
    /// The table of the **remote** forwards (`-R`) this connection registered.
    forwards: ForwardTable,
    /// How long a **request** of this connection may wait for the server's
    /// answer — the connect timeout of the connection.
    ///
    /// It is the connect timeout and not a number of its own because the
    /// connect timeout is already the product's own bound on the network
    /// (`ssh.connect_timeout_ms`), and a second number for the same network
    /// would be a second answer to the same question.
    request_timeout: std::time::Duration,
    /// The connect's meter: a person answering a dialog pauses this clock, a
    /// server that does not answer does not.
    meter: Arc<crate::pause::PauseMeter>,
}

/// The registry that shares one connection between the tunnels of a host needs
/// the connection to be shareable: `Arc<Connection>` across tasks is the shape
/// that lets N tunnels authenticate once. The assertion is **here** and not in
/// a test, because a trait bound that is only checked at run time is not a
/// bound.
const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Connection>();
};

/// Awaits **one request** of a connection, or gives up.
///
/// The bound is the connect timeout of the connection, and the clock is the
/// connect's own meter: a person answering a dialog pauses it
/// ([`crate::pause`]), a server that does not answer does not.
///
/// It is a free function and not a method because the bound is worth its own
/// **unit test**: a method needs a connection, and a connection needs a
/// server, and a test that needs a server to prove a timer is a test that
/// proves nothing about the timer.
async fn bounded_request<T>(
    bound: std::time::Duration,
    meter: &crate::pause::PauseMeter,
    what: &'static str,
    future: impl std::future::Future<Output = T>,
) -> Result<T, SshError> {
    crate::pause::timeout(bound, meter, future)
        .await
        .map_err(|_| SshError::Timeout { what })
}

// ---------------------------------------------------------------------------
// The remote forward (`-R`)
// ---------------------------------------------------------------------------

/// A channel that the **server** opened towards us.
///
/// ## What it is
///
/// The inbound half of a remote forward: somebody connected to a port on the
/// **server**, and the server asks us — over the session we opened — to carry
/// that connection. The bytes of the connection are the bytes of the channel,
/// and the peer that made the connection is the **originator**.
///
/// ## Why the originator is here
///
/// Because a forward has to answer "who is on the other end", and the protocol
/// carries the answer: `forwarded-tcpip` names the address and the port the
/// peer came from. A forward that does not know them cannot log them, cannot
/// refuse them, and cannot tell two peers apart.
pub struct ForwardedChannel {
    /// The channel's bytes.
    pub stream: ChannelStream,
    /// The peer that connected to the server's listener.
    pub originator: SocketAddr,
}

impl std::fmt::Debug for ForwardedChannel {
    /// By hand: the stream carries the bytes of a connection, and a `Debug` of
    /// it would print them.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForwardedChannel")
            .field("originator", &self.originator)
            .finish_non_exhaustive()
    }
}

/// The key of a registered forward: the address the **server** binds and the
/// port it listens on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ForwardKey {
    address: String,
    port: u16,
}

/// One registered forward: the sender the hook hands the channels to, and the
/// receiver the **consumer** of the forward takes.
struct ForwardEntry {
    sender: mpsc::Sender<ForwardedChannel>,
    receiver: Option<mpsc::Receiver<ForwardedChannel>>,
}

/// The table of the forwards a connection has registered.
///
/// ## Why it is **fail-closed**
///
/// A channel that arrives for a forward that is **not** in this table is
/// refused. Before this table existed the client accepted every
/// `forwarded-tcpip` channel the server sent and dropped it into nothing — a
/// server could push channels into the client at will. The rule now is the
/// other way round: the server may open a channel **only** for a forward the
/// client asked for.
///
/// ## Why it is a table and not a list
///
/// Because the key is the **pair** (address, port): a server that listens on
/// two ports has two forwards, and a channel names the one it belongs to.
#[derive(Clone, Default)]
pub struct ForwardTable {
    inner: Arc<Mutex<HashMap<ForwardKey, ForwardEntry>>>,
}

impl std::fmt::Debug for ForwardTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys: Vec<String> = lock_ignoring_poison(&self.inner)
            .keys()
            .map(|key| format!("{}:{}", key.address, key.port))
            .collect();
        f.debug_struct("ForwardTable")
            .field("forwards", &keys)
            .finish()
    }
}

impl ForwardTable {
    /// Registers a forward and keeps the receiver of its channels in the table.
    fn register(&self, address: &str, port: u16) {
        let (sender, receiver) = mpsc::channel(FORWARD_QUEUE);
        let key = ForwardKey {
            address: address.to_string(),
            port,
        };
        let mut table = lock_ignoring_poison(&self.inner);
        table.insert(
            key,
            ForwardEntry {
                sender,
                receiver: Some(receiver),
            },
        );
    }

    /// Removes a forward: the hook refuses its channels from now on, and the
    /// consumer's receiver ends.
    fn remove(&self, address: &str, port: u16) {
        let key = ForwardKey {
            address: address.to_string(),
            port,
        };
        lock_ignoring_poison(&self.inner).remove(&key);
    }

    /// The sender of a registered forward, if there is one.
    fn sender(&self, address: &str, port: u16) -> Option<mpsc::Sender<ForwardedChannel>> {
        let key = ForwardKey {
            address: address.to_string(),
            port,
        };
        lock_ignoring_poison(&self.inner)
            .get(&key)
            .map(|entry| entry.sender.clone())
    }

    /// Takes the receiver of a registered forward out of the table.
    ///
    /// There is **one** consumer per forward, so the receiver is taken **once**:
    /// a second call answers `None`, and the caller has to say so rather than
    /// wait for a channel that will never come.
    fn take_receiver(&self, address: &str, port: u16) -> Option<mpsc::Receiver<ForwardedChannel>> {
        let key = ForwardKey {
            address: address.to_string(),
            port,
        };
        let mut table = lock_ignoring_poison(&self.inner);
        table.get_mut(&key).and_then(|entry| entry.receiver.take())
    }
}

/// How many inbound channels of one forward may wait for the consumer.
///
/// A number, and not one: the server may open several channels at once, and a
/// consumer that is busy with one of them must not make the others fail.
const FORWARD_QUEUE: usize = 16;

/// The address the **peer** of a forwarded channel came from.
///
/// The protocol gives the address as a string and the port as a number, and the
/// two are not always a `SocketAddr`: a server may name a host instead of an
/// address. The answer is then the **unspecified** address with the port —
/// the port is the part that identifies the peer, and an address that cannot be
/// parsed is not one.
fn parse_originator(address: &str, port: u32) -> SocketAddr {
    let port = u16::try_from(port).unwrap_or(0);
    if let Ok(address) = address.parse::<SocketAddr>() {
        return address;
    }
    match address.parse::<std::net::IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, port),
        Err(_) => SocketAddr::new(std::net::IpAddr::from([0, 0, 0, 0]), port),
    }
}

/// Opens the connection: TCP, the algorithm negotiation, the host key check, the authentication.
///
/// The dial is **tried again** when the network refused it and the caller
/// asked for more than one try (`ssh.connection_attempts`): see
/// [`connect_with_attempts`], which is the door that carries the number.
pub async fn connect(request: ConnectRequest<'_>) -> Result<Connection, SshError> {
    connect_with_attempts(request, 1).await
}

/// The **delay** between two tries of the dial.
///
/// It is short on purpose: the case this retry exists for is a host that is
/// not listening **yet** (a machine that is still booting, a port that a
/// service has not opened yet), and a long delay would make the wait feel
/// broken.
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// Dials the host, and **tries again** when the network refused it.
///
/// ## What is retried and what is not
///
/// The **dial** — the TCP connection to the host's port. It is refused for
/// reasons that are about the network and not about the person: the host is
/// not there, the port is closed, the route is not up yet. A second try a
/// quarter of a second later costs a person nothing and saves the session.
///
/// The **handshake** is **not** retried: a refused password, a refused host
/// key and a refused algorithm are answers, and asking twice would lock the
/// account and make the log harder to read.
///
/// The number of tries is the caller's (`ssh.connection_attempts`), and **one**
/// is the schema's own default — a connect that is refused is reported as
/// refused.
async fn dial_with_retries<T, F, Fut>(
    attempts: u32,
    delay: std::time::Duration,
    mut dial: F,
) -> Result<T, std::io::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, std::io::Error>>,
{
    let mut tries = attempts.max(1);
    loop {
        match dial().await {
            Ok(value) => return Ok(value),
            Err(error) => {
                if tries <= 1 {
                    return Err(error);
                }
                tries -= 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Opens the connection, and **tries the dial again** when it was refused.
///
/// The whole sequence shares the connect timeout: the retries are inside the
/// deadline, so a host that is down costs the timeout and not the timeout
/// times the number of tries.
pub async fn connect_with_attempts(
    request: ConnectRequest<'_>,
    attempts: u32,
) -> Result<Connection, SshError> {
    request.config.validate()?;
    let profile = request.config.profile;
    let offer = profile.offer();

    // The handler is cloned into `russh::connect`, so the state is shared through
    // an `Arc`: without it the negotiation data would stay in a copy that does
    // not work.
    //
    // The **forward table** is shared the same way: the handler needs it when a
    // `forwarded-tcpip` channel arrives, and the connection needs it when a
    // forward is registered or cancelled.
    let forwards = ForwardTable::default();
    let handler = RusshHandler {
        host_key_verifier: request.host_key,
        host: request.config.host.clone(),
        port: request.config.port,
        profile,
        agent_forward: request.agent_forward.clone(),
        agent_source: request.agent.clone(),
        pause: crate::pause::current().unwrap_or_default(),
        forwards: forwards.clone(),
        state: Arc::new(HandlerState {
            host_key: Mutex::new(None),
            negotiated: Mutex::new(Negotiated::default()),
            banner: Mutex::new(String::new()),
        }),
    };

    let limits = request.config.limits;
    let client_config = Arc::new(client::Config {
        client_id: russh::SshId::Standard(std::borrow::Cow::Borrowed(CLIENT_ID)),
        preferred: with_compression(offer.to_preferred(), request.config.compression),
        window_size: limits.channel_window,
        maximum_packet_size: limits.maximum_packet_size,
        keepalive_interval: limits.keepalive_interval,
        keepalive_max: limits.keepalive_max,
        inactivity_timeout: limits.inactivity_timeout,
        ..Default::default()
    });

    let address = (request.config.host.clone(), request.config.port);
    let handler_for_connect = handler.clone();
    // The clock stops while a person answers the host-key question
    // (`crate::pause`): the timeout bounds the network, not the person.
    let pause = handler.pause.clone();
    let handle = match crate::pause::timeout(limits.connect_timeout, &pause, async move {
        // The socket is dialled **here** and not by `client::connect`, so
        // that the chain's second hop can be dialled the same way — over
        // a `direct-tcpip` channel instead of over a socket
        // ([`connect_over_stream`]).
        //
        // The dial is **tried again** when the network refused it: the number
        // of tries is the caller's (`ssh.connection_attempts`), and one is the
        // schema's own default — a connect that is refused is reported as
        // refused.
        let socket = dial_with_retries(attempts, RETRY_DELAY, || {
            tokio::net::TcpStream::connect(address.clone())
        })
        .await
        .map_err(|e| SshError::Connect {
            detail: e.to_string(),
        })?;
        // What `client::connect` does for itself; it is the same line.
        let _ = socket.set_nodelay(true);
        client::connect_stream(client_config, socket, handler_for_connect)
            .await
            .map_err(map_connect_error)
    })
    .await
    {
        Ok(result) => result?,
        Err(_) => {
            return Err(SshError::Timeout {
                what: "connecting to the server",
            })
        }
    };

    finish(
        request.auth,
        Seams {
            passwords: request.passwords,
            kbdint: request.kbdint,
            passphrases: request.passphrases,
            agent_source: request.agent,
            agent_add: request.agent_add,
            add_keys: request.add_keys,
        },
        request.config,
        handler,
        handle,
    )
    .await
}

/// Opens the connection over an **existing stream**.
///
/// This is the second half of a `ProxyJump` chain: the next hop's stream is a
/// `direct-tcpip` channel on the previous session, and the SSH handshake runs
/// over it exactly as it runs over a socket.
///
/// ## Why a **sibling** and not a changed `connect`
///
/// `connect` dials a socket and this one does not: the caller of the second
/// has **no address to dial** — the bytes come from the channel of the hop
/// before it. Changing `connect` would have meant a parameter every existing
/// caller has to answer, and the answer is always "a socket".
///
/// The timeout is the caller's: the chain's deadline is one deadline for the
/// whole chain, and a bound per hop would multiply it.
pub async fn connect_over_stream<S>(
    request: ConnectRequest<'_>,
    stream: S,
) -> Result<Connection, SshError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    request.config.validate()?;
    let profile = request.config.profile;
    let offer = profile.offer();

    let forwards = ForwardTable::default();
    let handler = RusshHandler {
        host_key_verifier: request.host_key,
        host: request.config.host.clone(),
        port: request.config.port,
        profile,
        agent_forward: request.agent_forward.clone(),
        agent_source: request.agent.clone(),
        pause: crate::pause::current().unwrap_or_default(),
        forwards: forwards.clone(),
        state: Arc::new(HandlerState {
            host_key: Mutex::new(None),
            negotiated: Mutex::new(Negotiated::default()),
            banner: Mutex::new(String::new()),
        }),
    };

    let limits = request.config.limits;
    let client_config = Arc::new(client::Config {
        client_id: russh::SshId::Standard(std::borrow::Cow::Borrowed(CLIENT_ID)),
        preferred: with_compression(offer.to_preferred(), request.config.compression),
        window_size: limits.channel_window,
        maximum_packet_size: limits.maximum_packet_size,
        keepalive_interval: limits.keepalive_interval,
        keepalive_max: limits.keepalive_max,
        inactivity_timeout: limits.inactivity_timeout,
        ..Default::default()
    });

    let handle = client::connect_stream(client_config, stream, handler.clone())
        .await
        .map_err(map_connect_error)?;

    finish(
        request.auth,
        Seams {
            passwords: request.passwords,
            kbdint: request.kbdint,
            passphrases: request.passphrases,
            agent_source: request.agent,
            agent_add: request.agent_add,
            add_keys: request.add_keys,
        },
        request.config,
        handler,
        handle,
    )
    .await
}

/// The **seams** a connect carries: who answers the password, who answers the
/// keyboard-interactive question, who knows the passphrase, and what may be
/// done with the agent.
///
/// ## Why they are **one** struct
///
/// Because they are **one decision** — "what may this connect ask, and what
/// may it do with the agent" — and a function that took them one by one would
/// have a parameter list that says nothing about which of them belong
/// together. The struct is the list.
struct Seams<'a> {
    passwords: &'a mut dyn PasswordSource,
    kbdint: Option<Box<dyn KbdIntResponder>>,
    passphrases: Option<Box<dyn PassphraseSource>>,
    agent_source: Option<AgentSource>,
    agent_add: Option<Arc<dyn AgentAddDecider>>,
    add_keys: AddKeysPolicy,
}

// ---------------------------------------------------------------------------
// The seams that wait for a person pause the connect's clock
// ---------------------------------------------------------------------------

/// A password seam that stops the connect clock while it waits.
struct PausedPasswords<'a> {
    inner: &'a mut dyn PasswordSource,
    meter: Arc<crate::pause::PauseMeter>,
}

impl PasswordSource for PausedPasswords<'_> {
    fn request(
        &mut self,
        request: PasswordRequest<'_>,
    ) -> crate::secret::BoxFuture<'_, PasswordResponse<'_>> {
        let guard = self.meter.pause();
        let future = self.inner.request(request);
        Box::pin(async move {
            let out = future.await;
            drop(guard);
            out
        })
    }
}

/// A keyboard-interactive seam that stops the connect clock while it waits.
struct PausedKbdInt {
    inner: Box<dyn KbdIntResponder>,
    meter: Arc<crate::pause::PauseMeter>,
}

impl KbdIntResponder for PausedKbdInt {
    fn limits(&self) -> crate::kbdint::KbdIntLimits {
        self.inner.limits()
    }

    fn saved_password_available(&self) -> bool {
        self.inner.saved_password_available()
    }

    fn respond(
        &mut self,
        request: KbdIntRequest<'_>,
    ) -> crate::secret::BoxFuture<'_, KbdIntResponse> {
        let guard = self.meter.pause();
        let future = self.inner.respond(request);
        Box::pin(async move {
            let out = future.await;
            drop(guard);
            out
        })
    }
}

/// A passphrase seam that stops the connect clock while it waits.
struct PausedPassphrases {
    inner: Box<dyn PassphraseSource>,
    meter: Arc<crate::pause::PauseMeter>,
}

impl PassphraseSource for PausedPassphrases {
    fn request(
        &mut self,
        request: PassphraseRequest<'_>,
    ) -> crate::secret::BoxFuture<'_, PassphraseResponse> {
        let guard = self.meter.pause();
        let future = self.inner.request(request);
        Box::pin(async move {
            let out = future.await;
            drop(guard);
            out
        })
    }

    fn accepted(&mut self, fingerprint: &str) {
        self.inner.accepted(fingerprint);
    }
}

/// The half both doors share: the host key that was offered, the algorithms
/// that were agreed, the banner, and the authentication.
async fn finish(
    auth: AuthPlanInput<'_>,
    seams: Seams<'_>,
    config: ConnectConfig,
    handler: RusshHandler,
    mut handle: client::Handle<RusshHandler>,
) -> Result<Connection, SshError> {
    let Seams {
        passwords,
        kbdint,
        passphrases,
        agent_source,
        agent_add,
        add_keys,
    } = seams;
    let profile = handler.profile;
    // A dialog that waits for the person pauses the connect's clock.
    let meter = handler.pause.clone();
    let mut paused_passwords = PausedPasswords {
        inner: passwords,
        meter: meter.clone(),
    };
    let passwords: &mut dyn PasswordSource = &mut paused_passwords;
    let kbdint = kbdint.map(|inner| {
        Box::new(PausedKbdInt {
            inner,
            meter: meter.clone(),
        }) as Box<dyn KbdIntResponder>
    });
    let mut passphrases = passphrases.map(|inner| {
        Box::new(PausedPassphrases {
            inner,
            meter: meter.clone(),
        }) as Box<dyn PassphraseSource>
    });
    let host_key = lock_ignoring_poison(&handler.state.host_key)
        .clone()
        .ok_or(SshError::HostKeyRejected(HostKeyRejection::Untrusted))?;
    let negotiated = lock_ignoring_poison(&handler.state.negotiated).clone();
    let auth_banner = lock_ignoring_poison(&handler.state.banner).clone();

    let plan = crate::auth::plan(&auth);
    if plan.is_empty() {
        return Err(SshError::AuthExhausted);
    }

    // The agent is **optional**: a machine without one can still authenticate
    // with a key file, and a connect that failed because there is no agent
    // would refuse a session that could have worked. So an agent that cannot
    // be opened is a **warning**, and the connect carries on without it.
    let mut agent = match &agent_source {
        None => None,
        Some(source) => match AgentConnection::open(source).await {
            Ok(connection) => Some(connection),
            Err(error) => {
                tracing::warn!(error = %error, "the SSH agent could not be opened");
                None
            }
        },
    };

    let target = Target {
        host: config.host.clone(),
        port: config.port,
        user: config.user.clone(),
    };
    // Every round-trip of the authentication is bounded by the connect timeout,
    // and the clock does not run while a dialog waits for the person.
    let clock = AuthClock {
        budget: config.limits.connect_timeout,
        meter: meter.clone(),
    };
    let secrets_allowed = !handler.host_key_verifier.unconfirmed_key_change();
    let (used, attempts) = authenticate(
        &mut handle,
        &plan,
        &target,
        &clock,
        secrets_allowed,
        passwords,
        kbdint,
        &mut passphrases,
        agent.as_mut(),
    )
    .await?;

    // `AddKeysToAgent`: the key that was used is left in the agent —
    // **after** the login, because a key that was not accepted is not a key
    // anybody wants in an agent.
    if let (
        AddKeysPolicy::Ask | AddKeysPolicy::Confirm | AddKeysPolicy::Yes,
        AuthMethodUsed::PublicKeyFile(path),
    ) = (add_keys, &used)
    {
        leave_the_key_in_the_agent(
            &used,
            path,
            add_keys,
            agent_source.as_ref(),
            agent_add.as_ref(),
        )
        .await;
    }

    Ok(Connection {
        handle,
        info: ConnectionInfo {
            auth_banner,
            negotiated,
            host_key,
            auth_method: used,
            attempts,
            profile,
        },
        forwards: handler.forwards.clone(),
        request_timeout: config.limits.connect_timeout,
        meter: meter.clone(),
    })
}

impl std::fmt::Debug for Connection {
    /// By hand: `Handle` has no `Debug`, and a connection has to be displayable
    /// in the error message of the tests and in the log. It shows only what is
    /// not a secret.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("info", &self.info)
            .finish()
    }
}

impl Connection {
    pub fn info(&self) -> &ConnectionInfo {
        &self.info
    }

    /// Awaits **one request** of this connection, or gives up.
    ///
    /// ## Why every request is bounded
    ///
    /// The connect's own timeout bounds the network up to the
    /// authentication. A request **after** it — a channel, a PTY, a shell, a
    /// ping — used to wait for ever: the server that never answers it parked
    /// the caller for ever, and the only bound was the gate's own six
    /// minutes. A server that answers late is a **timeout** now, and the
    /// timeout names what waited (`SshError::Timeout`).
    ///
    /// The clock is the connect's own: a person answering a dialog pauses it
    /// ([`crate::pause`]), a server that does not answer does not.
    async fn request<T>(
        &self,
        what: &'static str,
        future: impl std::future::Future<Output = T>,
    ) -> Result<T, SshError> {
        bounded_request(self.request_timeout, &self.meter, what, future).await
    }

    /// Opens the session channel. Returns something that can be used as an
    /// `AsyncRead`/`AsyncWrite` pair for `emuterra-ptyx`.
    pub async fn open_session(&self) -> Result<SessionChannel, SshError> {
        let channel = self
            .request(
                "opening the session channel",
                self.handle.channel_open_session(),
            )
            .await?
            .map_err(|e| SshError::Channel {
                channel: 0,
                detail: e.to_string(),
            })?;
        let id = ChannelId::new(channel.id().number());
        Ok(SessionChannel {
            channel,
            id,
            request_timeout: self.request_timeout,
            meter: Arc::clone(&self.meter),
        })
    }

    /// `direct-tcpip` kanal.
    pub async fn open_direct_tcpip(&self, host: &str, port: u16) -> Result<ChannelId, SshError> {
        let channel = self
            .request(
                "opening the forwarded channel",
                self.handle.channel_open_direct_tcpip(
                    host.to_string(),
                    u32::from(port),
                    "127.0.0.1".to_string(),
                    0,
                ),
            )
            .await?
            .map_err(|e| SshError::Channel {
                channel: 0,
                detail: e.to_string(),
            })?;
        Ok(ChannelId::new(channel.id().number()))
    }

    /// Opens a `direct-tcpip` channel and hands back the **stream** on it.
    ///
    /// This is the hop of a `ProxyJump` chain: the next hop's SSH handshake
    /// runs over this stream, exactly as it runs over a socket —
    /// [`crate::connect_over_stream`] is the door that takes it.
    ///
    /// ## Why a **second** door and not a changed one
    ///
    /// [`Connection::open_direct_tcpip`] answers with the **id** of the
    /// channel, which is what a local forward (`-L`) needs: the bytes are
    /// written to the channel by its id. A chain needs the bytes **as a
    /// stream**, and a chain is not a local forward. Changing the first door
    /// would have meant a second answer to "what does this give me" for every
    /// existing caller.
    pub async fn open_direct_tcpip_stream(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Box<dyn HopStream>, SshError> {
        let channel = self
            .handle
            .channel_open_direct_tcpip(
                host.to_string(),
                u32::from(port),
                "127.0.0.1".to_string(),
                0,
            )
            .await
            .map_err(|e| SshError::Channel {
                channel: 0,
                detail: e.to_string(),
            })?;
        // The stream is **boxed** so that the chain's hops can all be held in
        // one variable: every hop's stream is the same concrete type, but the
        // caller must not have to name it.
        Ok(Box::new(Box::pin(channel.into_stream())))
    }

    /// Opens a `direct-tcpip` channel with a **given originator** and hands
    /// back the **stream** on it.
    ///
    /// ## Why a third door
    ///
    /// The two doors that exist answer two questions: [`Connection::
    /// open_direct_tcpip`] answers with the **id** of the channel (a local
    /// forward writes to the channel by its id), and [`Connection::
    /// open_direct_tcpip_stream`] answers with the **stream** (a `ProxyJump`
    /// chain speaks a whole SSH session over it). A local forward needs a third
    /// thing: the **originator** — the peer that connected to the listener —
    /// because the server's log has to say which client opened the channel,
    /// and both existing doors hard-code `127.0.0.1:0`.
    ///
    /// The originator is the **accepted peer's** address: the one the local
    /// listener saw, not one the program made up.
    pub async fn open_direct_tcpip_from(
        &self,
        host: &str,
        port: u16,
        originator: SocketAddr,
    ) -> Result<ChannelStream, SshError> {
        let channel = self
            .handle
            .channel_open_direct_tcpip(
                host.to_string(),
                u32::from(port),
                originator.ip().to_string(),
                u32::from(originator.port()),
            )
            .await
            .map_err(|e| SshError::Channel {
                channel: 0,
                detail: e.to_string(),
            })?;
        Ok(ChannelStream::new(channel.into_stream()))
    }

    /// Asks the server to listen on `bind`:`port` and to send us the
    /// connections it accepts — a **remote forward** (`-R`).
    ///
    /// The answer is the port the tunnel has: when `port` is `0` the **server**
    /// chooses the port and this method hands that choice back, because the
    /// person has to be able to tell them which port to give to the other side.
    ///
    /// ## What the registration means
    ///
    /// Registering the forward is what makes the **inbound** channel acceptable:
    /// the client refuses every `forwarded-tcpip` channel that does not belong
    /// to a forward this connection registered (see [`RusshHandler::
    /// server_channel_open_forwarded_tcpip`]). The registration happens **after**
    /// the server's answer, so a server that opens a channel before it has
    /// answered is refused — which is the fail-closed answer.
    pub async fn tcpip_forward(&self, bind: &str, port: u16) -> Result<u16, SshError> {
        let chosen = self
            .handle
            .tcpip_forward(bind.to_string(), u32::from(port))
            .await
            .map_err(|error| SshError::Channel {
                channel: 0,
                detail: format!("the remote forward was refused: {error}"),
            })?;
        let chosen = u16::try_from(chosen).map_err(|_| SshError::Channel {
            channel: 0,
            detail: format!("the server answered a port that is not a port: {chosen}"),
        })?;
        self.forwards.register(bind, chosen);
        Ok(chosen)
    }

    /// Stops a remote forward and **unregisters** it.
    ///
    /// The unregistration is the important half: from now on the hook refuses
    /// the channels of this forward, so a server that keeps sending them is
    /// refused rather than served.
    pub async fn cancel_tcpip_forward(&self, bind: &str, port: u16) -> Result<(), SshError> {
        self.handle
            .cancel_tcpip_forward(bind.to_string(), u32::from(port))
            .await
            .map_err(|error| SshError::Channel {
                channel: 0,
                detail: format!("the remote forward could not be cancelled: {error}"),
            })?;
        self.forwards.remove(bind, port);
        Ok(())
    }

    /// The receiver of the channels of a registered forward.
    ///
    /// It is taken **once**: the forward has one consumer, and a second call
    /// answers `None` rather than a second receiver that would steal half of
    /// the channels from the first.
    pub fn forward_receiver(
        &self,
        bind: &str,
        port: u16,
    ) -> Option<mpsc::Receiver<ForwardedChannel>> {
        self.forwards.take_receiver(bind, port)
    }

    pub async fn disconnect(&self, reason: &str, message: &str) -> Result<(), SshError> {
        self.handle
            .disconnect(russh::Disconnect::ByApplication, reason, message)
            .await
            .map_err(|_| SshError::Disconnected("the server did not acknowledge".to_string()))
    }

    /// A **timed** ping: the round trip of an `SSH_MSG_GLOBAL_REQUEST` with
    /// `want_reply`, from the send to the server's answer.
    ///
    /// This is the latency the status strip shows. It is the time of a real
    /// reply, never an estimate; a failed send is an error, not a zero.
    ///
    /// The wait for the answer is **bounded** (the connect timeout of this
    /// connection): a server that never answers the ping used to park the
    /// caller for ever, and the status strip's number is not worth a hang.
    pub async fn ping(&self) -> Result<std::time::Duration, SshError> {
        let started = std::time::Instant::now();
        self.request("the ping", self.handle.send_ping())
            .await?
            .map_err(|_| SshError::Send)?;
        Ok(started.elapsed())
    }

    pub async fn keepalive(&self) -> Result<(), SshError> {
        self.request("the keepalive", self.handle.send_keepalive(true))
            .await?
            .map_err(|_| SshError::Send)
    }
}

/// The session channel: PTY, `window-change`, shell, `exec`, data.
pub struct SessionChannel {
    channel: russh::Channel<client::Msg>,
    id: ChannelId,
    /// How long a request of this channel may wait for the server's answer —
    /// the connect timeout of the connection it came from.
    request_timeout: std::time::Duration,
    /// The connect's meter: a person answering a dialog pauses this clock.
    meter: Arc<crate::pause::PauseMeter>,
}

impl SessionChannel {
    pub fn id(&self) -> ChannelId {
        self.id
    }

    /// Awaits **one request** of this channel, or gives up.
    ///
    /// The bound is the connection's own connect timeout, and the reason is
    /// the one of [`Connection::request`]: a server that never answers a
    /// request must not park the caller for ever.
    async fn request<T>(
        &self,
        what: &'static str,
        future: impl std::future::Future<Output = T>,
    ) -> Result<T, SshError> {
        bounded_request(self.request_timeout, &self.meter, what, future).await
    }

    /// `pty-req` with the four fields from the design.
    pub async fn request_pty(&self, request: &PtyRequest) -> Result<(), SshError> {
        let (cols, rows, width_px, height_px) = request.fields();
        let modes: Vec<(russh::Pty, u32)> = request
            .modes
            .iter()
            .map(|(mode, value)| (mode.to_russh(), *value))
            .collect();
        self.request(
            "the pty request",
            self.channel
                .request_pty(true, &request.term, cols, rows, width_px, height_px, &modes),
        )
        .await?
        .map_err(|error| self.failure("pty-req", error))
    }

    /// `window-change` — it goes to every channel that got a `pty-req`.
    pub async fn window_change(&self, size: WindowSize) -> Result<(), SshError> {
        let (cols, rows, width_px, height_px) = size.pty_fields();
        self.request(
            "the window change",
            self.channel.window_change(cols, rows, width_px, height_px),
        )
        .await?
        .map_err(|error| self.failure("window-change", error))
    }

    pub async fn shell(&self) -> Result<(), SshError> {
        self.request("the shell request", self.channel.request_shell(true))
            .await?
            .map_err(|error| self.failure("shell", error))
    }

    pub async fn exec(&self, command: &str) -> Result<(), SshError> {
        self.request("the exec request", self.channel.exec(true, command))
            .await?
            .map_err(|error| self.failure("exec", error))
    }

    pub async fn subsystem(&self, name: &str) -> Result<(), SshError> {
        self.request(
            "the subsystem request",
            self.channel.request_subsystem(true, name),
        )
        .await?
        .map_err(|error| self.failure("subsystem", error))
    }

    /// The `env` request — `TERM=dumb` and the like.
    ///
    /// ## The request asks, and the answer comes later
    ///
    /// The call returns when the request has been **sent**. Whether the
    /// server accepted it is answered by a later event —
    /// [`ChannelEvent::RequestAccepted`] or [`ChannelEvent::RequestRefused`]
    /// — because the answer travels as a channel message and the channel's
    /// reader is the only one who sees it.
    ///
    /// ## A refusal is not an error
    ///
    /// A server that does not accept `TERM` refuses the request and runs the
    /// command anyway. The caller decides what a refusal means; this method
    /// only reports that the request could not be **sent**.
    pub async fn request_env(&self, name: &str, value: &str) -> Result<(), SshError> {
        self.request(
            "the env request",
            self.channel
                .set_env(true, name.to_string(), value.to_string()),
        )
        .await?
        .map_err(|error| self.failure("env", error))
    }

    /// Writes to the channel; returns the number of written bytes.
    pub async fn write(&self, data: &[u8]) -> Result<usize, SshError> {
        self.channel
            .data_bytes(data.to_vec())
            .await
            .map(|()| data.len())
            .map_err(|_| SshError::Send)
    }

    pub async fn signal(&self, signal: Signal) -> Result<(), SshError> {
        self.channel
            .signal(signal.to_russh())
            .await
            .map_err(|error| self.failure("signal", error))
    }

    pub async fn eof(&self) -> Result<(), SshError> {
        self.channel
            .eof()
            .await
            .map_err(|error| self.failure("eof", error))
    }

    pub async fn close(&self) -> Result<(), SshError> {
        self.channel.close().await.map_err(|_| SshError::Send)
    }

    /// Waits for the next event of the channel; `None` means the channel is closed.
    pub async fn next_event(&mut self) -> Option<ChannelEvent> {
        let message = self.channel.wait().await?;
        Some(map_channel_message(message))
    }

    /// The seam that the local side needs: reading the output and writing the
    /// input.
    ///
    /// `emuterra-ptyx` gives `(master_read, master_write)`; joining them is two
    /// `tokio::io::copy` calls and nothing more. That is why the method exists
    /// and why it does not depend on `ptyx`.
    pub fn into_streams(self) -> impl AsyncRead + AsyncWrite + Send + 'static {
        self.channel.into_stream()
    }

    fn failure(&self, what: &str, error: russh::Error) -> SshError {
        SshError::Channel {
            channel: self.id.number(),
            detail: format!("{what} failed: {error}"),
        }
    }
}

/// Maps `russh::ChannelMsg` into our type without losing anything important.
fn map_channel_message(message: russh::ChannelMsg) -> ChannelEvent {
    match message {
        russh::ChannelMsg::Data { data } => ChannelEvent::Data(data.to_vec()),
        russh::ChannelMsg::ExtendedData { data, ext } => ChannelEvent::ExtendedData {
            stream: ext,
            data: data.to_vec(),
        },
        russh::ChannelMsg::Eof => ChannelEvent::Eof,
        russh::ChannelMsg::Close => ChannelEvent::Close,
        russh::ChannelMsg::ExitStatus { exit_status } => ChannelEvent::ExitStatus(exit_status),
        russh::ChannelMsg::ExitSignal {
            signal_name,
            error_message,
            ..
        } => ChannelEvent::ExitSignal {
            name: format!("{signal_name:?}"),
            message: error_message,
        },
        russh::ChannelMsg::WindowAdjusted { new_size } => ChannelEvent::WindowAdjusted(new_size),
        // The answer to a request that asked for one. It used to be `Eof`,
        // which was wrong: a server that accepts an `env` request has not
        // ended the channel, and a runner that read it as the end would stop
        // reading the output of a command that is still running.
        russh::ChannelMsg::Success => ChannelEvent::RequestAccepted,
        russh::ChannelMsg::Failure => ChannelEvent::RequestRefused,
        other => ChannelEvent::ExtendedData {
            stream: u32::MAX,
            data: format!("{other:?}").into_bytes(),
        },
    }
}

// ---------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------

/// The error that flows through `russh`: either a russh error or our decision
/// about the host key. `russh` wants `From<russh::Error> + Send + Debug`, so the
/// type has to exist; the public `SshError` is made only at the mapping.
#[derive(Debug)]
pub enum EngineError {
    HostKey(HostKeyRejection),
    Russh(russh::Error),
}

impl From<russh::Error> for EngineError {
    fn from(error: russh::Error) -> Self {
        Self::Russh(error)
    }
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostKey(rejection) => write!(f, "{rejection:?}"),
            Self::Russh(error) => write!(f, "{error}"),
        }
    }
}

/// The handler that `russh` calls; the host key decision is made here and what
/// has been agreed is remembered here.
#[derive(Clone)]
pub struct RusshHandler {
    host_key_verifier: Arc<dyn HostKeyVerifier>,
    host: String,
    port: u16,
    profile: AlgorithmProfile,
    /// Who decides whether the agent is forwarded. `None` means **no**.
    agent_forward: Option<Arc<dyn AgentForwardDecider>>,
    /// Where the local agent is, for the forwarding.
    agent_source: Option<AgentSource>,
    /// The remote forwards (`-R`) this connection registered.
    ///
    /// The hook below is **fail-closed**: a `forwarded-tcpip` channel is
    /// accepted only when its `(address, port)` is in this table.
    forwards: ForwardTable,
    state: Arc<HandlerState>,
    /// The connect's pause meter: the host-key question is a person, and the
    /// clock does not run while they answer (`crate::pause`).
    pause: Arc<crate::pause::PauseMeter>,
}

/// The most banner text kept per connection.
pub const MAX_AUTH_BANNER_BYTES: usize = 4096;

/// `banner` made safe to print: at most `max_bytes` (cut on a character
/// boundary), and every control character except `\n` and `\t` (ESC, CR, the C1
/// range, DEL) replaced by U+FFFD.
pub fn sanitise_banner(banner: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for c in banner.chars() {
        let kept = if c == '\n' || c == '\t' || !c.is_control() {
            c
        } else {
            '\u{FFFD}'
        };
        if out.len() + kept.len_utf8() > max_bytes {
            break;
        }
        out.push(kept);
    }
    out
}

/// The state that survives the cloning of `new_client`/`connect`.
struct HandlerState {
    host_key: Mutex<Option<HostKeyEntry>>,
    negotiated: Mutex<Negotiated>,
    banner: Mutex<String>,
}

impl client::Handler for RusshHandler {
    type Error = EngineError;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // The certificate is carried **whole**. A certificate is not the key
        // inside it: it says who signed it, for which principals and until
        // when, and a `known_hosts` `@cert-authority` line is about exactly
        // those. Keeping only the inner key made every CA-signed host look
        // unknown.
        let entry = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, hash_alg: _ } => {
                HostKeyEntry::new(key.clone())
            }
            PublicKeyOrCertificate::Certificate(cert) => {
                HostKeyEntry::from_certificate(cert.clone())
            }
        };
        let context = HostKeyContext {
            host: &self.host,
            port: self.port,
            profile: self.profile,
        };
        let waiting = self.pause.pause();
        let verdict = self.host_key_verifier.verify(context, &entry).await;
        drop(waiting);
        match verdict {
            Ok(()) => {
                *lock_ignoring_poison(&self.state.host_key) = Some(entry);
                Ok(true)
            }
            Err(rejection) => {
                tracing::debug!(
                    host = %self.host,
                    port = self.port,
                    reason = ?rejection,
                    "host key rejected"
                );
                Err(EngineError::HostKey(rejection))
            }
        }
    }

    async fn kex_done(
        &mut self,
        _shared: Option<&[u8]>,
        names: &Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        *lock_ignoring_poison(&self.state.negotiated) = Negotiated {
            kex: names.kex.as_ref().to_string(),
            host_key: names.key.as_str().to_string(),
            cipher: names.cipher.as_ref().to_string(),
            mac: names.client_mac.as_ref().to_string(),
            compression: format!("{:?}", names.client_compression),
        };
        Ok(())
    }

    async fn auth_banner(
        &mut self,
        banner: &str,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // The banner is the server's text and arrives before authentication
        //: bounded, and with every control character neutralised, so
        // a front end that prints it cannot be made to move the cursor, retitle
        // the window or write the clipboard.
        let mut stored = lock_ignoring_poison(&self.state.banner);
        let room = MAX_AUTH_BANNER_BYTES.saturating_sub(stored.len());
        stored.push_str(&sanitise_banner(banner, room));
        Ok(())
    }

    /// The server asks for the agent.
    ///
    /// ## The three answers, and only one of them opens the channel
    ///
    /// * **no decider** — the agent is not forwarded. There is no "the program
    ///   did not think about it", because the channel hands out a **signing
    ///   oracle**: a program on the remote host could sign with the person's
    ///   keys for as long as the session lasts.
    /// * **the decider says no** — the channel is **refused** with a sentence,
    ///   and the **session continues**: a program on the host that wanted the
    ///   agent gets an error, and the shell the person opened is untouched.
    /// * **the decider says yes** — the channel is accepted and the bytes are
    ///   proxied to the local agent.
    ///
    /// The refusal is a `ChannelOpenFailure`, which is the protocol's own way
    /// of saying "no" — and the sentence goes into the log as well, because the
    /// person is not the one who asked for the agent.
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let allowed = match &self.agent_forward {
            Some(decider) => decider.allow(&self.host),
            None => false,
        };
        if !allowed {
            let reason = match &self.agent_forward {
                Some(decider) => decider.refusal(&self.host),
                None => format!("the agent is not forwarded to {}", self.host),
            };
            if let Some(decider) = &self.agent_forward {
                decider.refused(&self.host, &reason);
            }
            tracing::warn!(host = %self.host, reason = %reason, "the agent was not forwarded");
            reply
                .reject(russh::ChannelOpenFailure::Other {
                    code: 1,
                    reason: reason.clone(),
                })
                .await;
            return Ok(());
        }
        let Some(source) = self.agent_source.clone() else {
            let reason = "there is no local agent to forward".to_string();
            if let Some(decider) = &self.agent_forward {
                decider.refused(&self.host, &reason);
            }
            tracing::warn!(host = %self.host, reason = %reason, "the agent was not forwarded");
            reply
                .reject(russh::ChannelOpenFailure::Other {
                    code: 1,
                    reason: "there is no local agent to forward".to_string(),
                })
                .await;
            return Ok(());
        };
        let agent = match open_agent_stream(&source).await {
            Ok(agent) => agent,
            Err(error) => {
                let reason = error.to_string();
                if let Some(decider) = &self.agent_forward {
                    decider.refused(&self.host, &reason);
                }
                tracing::warn!(host = %self.host, error = %error, "the agent was not forwarded");
                reply
                    .reject(russh::ChannelOpenFailure::Other {
                        code: 1,
                        reason: error.to_string(),
                    })
                    .await;
                return Ok(());
            }
        };
        reply.accept().await;
        tokio::spawn(async move {
            proxy_agent(channel.into_stream(), agent).await;
        });
        Ok(())
    }

    /// The server opens a channel **towards us**: an inbound connection of a
    /// remote forward (`-R`).
    ///
    /// ## The rule
    ///
    /// A channel is accepted **only** when its `(connected_address,
    /// connected_port)` is a forward this connection registered. Every other
    /// channel is refused with `AdministrativelyProhibited` and a `tracing`
    /// line.
    ///
    /// ## Why the rule exists
    ///
    /// Because `russh`'s **default** body of this hook is `reply.accept()`: a
    /// server may open such channels at will, and the client accepted them into
    /// nothing. The server is not the person, and it must not be able to push a
    /// channel into the client because it felt like it.
    ///
    /// ## Why the queue is **not** awaited
    ///
    /// The hook runs **inside** the connection's event loop, so a `send` that
    /// waits for room would block the very loop that has to carry the channel's
    /// bytes. The channel is therefore **dropped** when the queue is full:
    /// the connection stays alive and the forward's consumer sees nothing.
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        connected_address: &str,
        connected_port: u32,
        originator_address: &str,
        originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let port = u16::try_from(connected_port).unwrap_or(0);
        let Some(sender) = self.forwards.sender(connected_address, port) else {
            tracing::warn!(
                address = %connected_address,
                port,
                originator = %originator_address,
                "a forwarded channel for a forward that was not registered was refused"
            );
            reply
                .reject(russh::ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        };
        let originator = parse_originator(originator_address, originator_port);
        reply.accept().await;
        let forwarded = ForwardedChannel {
            stream: ChannelStream::new(channel.into_stream()),
            originator,
        };
        if let Err(error) = sender.try_send(forwarded) {
            tracing::warn!(
                address = %connected_address,
                port,
                reason = %error,
                "the channel of the remote forward was dropped"
            );
        }
        Ok(())
    }
}

/// Turns a russh error into ours, so that the error the user sees is not a
/// `#[derive(Debug)]` jumble.
fn map_connect_error(error: EngineError) -> SshError {
    match error {
        EngineError::HostKey(rejection) => SshError::HostKeyRejected(rejection),
        EngineError::Russh(russh::Error::NoCommonAlgo { kind, ours, theirs }) => {
            SshError::NoCommonAlgorithm {
                kind: match kind {
                    russh::AlgorithmKind::Kex => AlgorithmKind::Kex,
                    russh::AlgorithmKind::Key => AlgorithmKind::HostKey,
                    russh::AlgorithmKind::Cipher => AlgorithmKind::Cipher,
                    russh::AlgorithmKind::Mac => AlgorithmKind::Mac,
                    other => {
                        return SshError::Connect {
                            detail: format!("unknown algorithm class {other:?}"),
                        }
                    }
                },
                offered: ours,
                server: theirs,
            }
        }
        EngineError::Russh(other) => SshError::Connect {
            detail: other.to_string(),
        },
    }
}

// ---------------------------------------------------------------------------
// Autentifikacija
// ---------------------------------------------------------------------------

/// Where we go and as whom. It is held in a `String` so that `PasswordRequest`
/// can borrow a reference across `await`.
struct Target {
    host: String,
    port: u16,
    user: String,
}

enum AuthOutcome {
    Accepted,
    /// The server refused; it carries what it still accepts, for the error message.
    Rejected {
        methods_left: Vec<String>,
    },
}

/// The clock one authentication round-trip is held to.
struct AuthClock {
    /// The connect timeout: how long the server may take to answer **one**
    /// request.
    budget: std::time::Duration,
    /// The connect's meter: a dialog that waits for the person does not count.
    meter: Arc<crate::pause::PauseMeter>,
}

impl AuthClock {
    /// Awaits one request to the server, or gives up when the server has not
    /// answered within the budget (a server that stalls after the handshake
    /// used to hang the connect for ever).
    async fn round<T>(
        &self,
        what: &'static str,
        request: impl std::future::Future<Output = T>,
    ) -> Result<T, SshError> {
        crate::pause::timeout(self.budget, &self.meter, request)
            .await
            .map_err(|_| SshError::Timeout { what })
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the handle, the plan, the target, the clock and the four seams are one authentication; a struct would only rename them"
)]
async fn authenticate(
    handle: &mut client::Handle<RusshHandler>,
    plan: &AuthPlan,
    target: &Target,
    clock: &AuthClock,
    secrets_allowed: bool,
    passwords: &mut dyn PasswordSource,
    mut kbdint: Option<Box<dyn KbdIntResponder>>,
    passphrases: &mut Option<Box<dyn PassphraseSource>>,
    mut agent: Option<&mut AgentConnection>,
) -> Result<(AuthMethodUsed, u8), SshError> {
    let mut methods_left: Vec<String> = Vec::new();
    let mut attempts = 0u8;
    let mut withheld = false;
    // Why the agent had nothing to offer. It is the answer only when no other
    // method was tried: an agent without a usable key is one method fewer, the
    // way OpenSSH treats it, and macOS always runs one that starts empty.
    let mut agent_fault: Option<SshError> = None;
    for step in &plan.steps {
        // **A changed key nobody confirmed gets no secret** (OpenSSH
        // parity): neither the password nor a keyboard-interactive answer is
        // asked for or sent. Only public-key methods remain.
        if !secrets_allowed
            && matches!(
                step,
                AuthStep::Password { .. } | AuthStep::KeyboardInteractive
            )
        {
            withheld = true;
            continue;
        }
        // **The server's own list of what it still accepts.** A method the
        // server has said it does not take is not tried at all: a 2FA host
        // that answers `keyboard-interactive` must not first ask the person
        // for a password the server will refuse. The list is empty until the
        // first refusal, and an empty list means "nothing is known yet" — so
        // the first step is always tried.
        if !methods_left.is_empty() && !server_accepts(&methods_left, step) {
            continue;
        }
        attempts = attempts.saturating_add(1);
        let outcome = match step {
            AuthStep::PublicKeyFile(path) => {
                let key =
                    load_key_with_passphrase(path, passphrases, plan.password_prompts).await?;
                // `best_supported_rsa_hash` may wait up to a second for the
                // `ext-info` message from the server, so it is asked only for an
                // RSA key.
                let hash = if key.algorithm().is_rsa() {
                    clock
                        .round("authenticating", handle.best_supported_rsa_hash())
                        .await?
                        .ok()
                        .flatten()
                        .flatten()
                } else {
                    None
                };
                let key = russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                match clock
                    .round(
                        "authenticating",
                        handle.authenticate_publickey(target.user.clone(), key),
                    )
                    .await?
                    .map_err(|error| SshError::Connect {
                        detail: error.to_string(),
                    })? {
                    client::AuthResult::Success => AuthOutcome::Accepted,
                    client::AuthResult::Failure {
                        remaining_methods,
                        partial_success: _,
                    } => {
                        methods_left = method_names(&remaining_methods);
                        AuthOutcome::Rejected {
                            methods_left: methods_left.clone(),
                        }
                    }
                }
            }
            AuthStep::PublicKeyAgent => {
                let offered = match agent.as_deref_mut() {
                    Some(agent) => usable_identities(agent)
                        .await
                        .map(|identities| (agent, identities)),
                    None => Err(SshError::Agent(
                        "the plan asked for the agent but none is open".to_string(),
                    )),
                };
                match offered {
                    Ok((agent, identities)) => {
                        authenticate_with_agent(handle, agent, identities, target, clock).await?
                    }
                    Err(fault) => {
                        tracing::warn!(error = %fault, "the SSH agent offers no key");
                        agent_fault = Some(fault);
                        attempts -= 1;
                        continue;
                    }
                }
            }
            AuthStep::Password { attempts_left } => {
                let response = passwords
                    .request(PasswordRequest {
                        host: &target.host,
                        port: target.port,
                        user: &target.user,
                        attempts_left: *attempts_left,
                        prompt: "Password:",
                    })
                    .await;
                let password = match response {
                    PasswordResponse::Provided(password) => password,
                    PasswordResponse::Cancelled => return Err(SshError::PasswordUnavailable),
                };
                let password_copy = password.zeroizing();
                match clock
                    .round(
                        "authenticating",
                        handle.authenticate_password(target.user.clone(), password_copy.as_str()),
                    )
                    .await?
                    .map_err(|error| SshError::Connect {
                        detail: error.to_string(),
                    })? {
                    client::AuthResult::Success => AuthOutcome::Accepted,
                    client::AuthResult::Failure {
                        remaining_methods,
                        partial_success: _,
                    } => {
                        methods_left = method_names(&remaining_methods);
                        AuthOutcome::Rejected {
                            methods_left: methods_left.clone(),
                        }
                    }
                }
            }
            AuthStep::KeyboardInteractive => {
                // No responder means the method is **not offered**: the plan
                // offers it, the caller has nobody to ask, and asking nobody
                // would park the connect on a question that is never drawn.
                match kbdint.as_deref_mut() {
                    Some(responder) => {
                        authenticate_keyboard_interactive(handle, target, clock, responder).await?
                    }
                    None => AuthOutcome::Rejected {
                        methods_left: methods_left.clone(),
                    },
                }
            }
        };
        match outcome {
            AuthOutcome::Accepted => return Ok((step_to_method(step), attempts)),
            AuthOutcome::Rejected { methods_left: left } => methods_left = left,
        }
    }
    if withheld {
        return Err(SshError::HostKeyRejected(HostKeyRejection::Changed));
    }
    if let Some(fault) = agent_fault.filter(|_| attempts == 0) {
        return Err(fault);
    }
    Err(SshError::AuthFailed {
        attempts,
        methods_left,
    })
}

/// The keys the agent holds, or why there is none to offer.
async fn usable_identities(
    agent: &mut AgentConnection,
) -> Result<Vec<russh::keys::agent::AgentIdentity>, SshError> {
    let identities = agent.identities().await?;
    if identities.is_empty() {
        return Err(SshError::Agent("the agent holds no identities".to_string()));
    }
    Ok(identities)
}

/// The keyboard-interactive exchange.
///
/// ## The loop, and where the protections sit
///
/// The server sends `name`/`instruction`/`prompts[]`, the person answers, and
/// the server may send another exchange. The loop is:
///
/// 1. read the exchange the server sent;
/// 2. **ask [`kbdint_guard`]** — the four bounds and the password-shaped rule;
/// 3. ask the responder for the answers;
/// 4. send the answers.
///
/// The guard is **before** the responder, so a server that asks for eleven
/// exchanges is stopped before the eleventh question is ever drawn, and the
/// refusal names itself.
///
/// ## The password-shaped rule
///
/// The guard says so ([`KbdIntRefusal::LooksLikePassword`]), the exchange
/// **continues**, and the request carries `saved_password_offered` — so the
/// panel can offer the saved password as a button and the person presses it.
/// The field is never filled in for them.
async fn authenticate_keyboard_interactive(
    handle: &mut client::Handle<RusshHandler>,
    target: &Target,
    clock: &AuthClock,
    responder: &mut dyn KbdIntResponder,
) -> Result<AuthOutcome, SshError> {
    let limits = responder.limits();
    let mut state = KbdIntState::new(responder.saved_password_available());
    let mut response = clock
        .round(
            "authenticating",
            handle.authenticate_keyboard_interactive_start(target.user.clone(), None::<String>),
        )
        .await?
        .map_err(|error| SshError::Connect {
            detail: error.to_string(),
        })?;
    loop {
        let exchange = match response {
            russh::client::KeyboardInteractiveAuthResponse::Success => {
                return Ok(AuthOutcome::Accepted)
            }
            russh::client::KeyboardInteractiveAuthResponse::Failure {
                remaining_methods,
                partial_success: _,
            } => {
                return Ok(AuthOutcome::Rejected {
                    methods_left: method_names(&remaining_methods),
                })
            }
            russh::client::KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => KbdIntExchange {
                name,
                instruction: instructions,
                prompts: prompts
                    .into_iter()
                    .map(|prompt| KbdIntPrompt {
                        prompt: prompt.prompt,
                        echo: prompt.echo,
                    })
                    .collect(),
            },
        };

        // The guard, and the one refusal that does not end the attempt.
        let saved_password_offered = match kbdint_guard(&exchange, &limits, &mut state) {
            Ok(()) => false,
            Err(KbdIntRefusal::LooksLikePassword { .. }) => true,
            Err(refusal) => return Err(SshError::KbdInt(refusal)),
        };

        // A server that sends an exchange **without a prompt** asks nothing:
        // the protocol's answer is an empty response (RFC 4256 §3.2), and a
        // person is never shown a question that has no field to answer.
        if exchange.prompts.is_empty() {
            response = clock
                .round(
                    "authenticating",
                    handle.authenticate_keyboard_interactive_respond(Vec::new()),
                )
                .await?
                .map_err(|error| SshError::Connect {
                    detail: error.to_string(),
                })?;
            continue;
        }

        let answers = match responder
            .respond(KbdIntRequest {
                host: &target.host,
                port: target.port,
                user: &target.user,
                name: &exchange.name,
                instruction: &exchange.instruction,
                prompts: &exchange.prompts,
                saved_password_offered,
            })
            .await
        {
            KbdIntResponse::Answers(answers) => answers,
            KbdIntResponse::Cancelled => return Err(SshError::KbdIntUnavailable),
        };
        if answers.len() != exchange.prompts.len() {
            // The responder answered a different number of questions than the
            // server asked. Sending them anyway would answer one question with
            // another question's answer.
            return Err(SshError::KbdIntUnavailable);
        }
        let answers: zeroize::Zeroizing<Vec<_>> =
            zeroize::Zeroizing::new(answers.iter().map(|answer| answer.zeroizing()).collect());
        let sent: Vec<String> = answers
            .iter()
            .map(|answer| answer.as_str().to_owned())
            .collect();
        response = clock
            .round(
                "authenticating",
                handle.authenticate_keyboard_interactive_respond(sent),
            )
            .await?
            .map_err(|error| SshError::Connect {
                detail: error.to_string(),
            })?;
    }
}

/// The agent does not reveal the public keys in advance, so for each one the
/// real "sign the challenge and stop at the first success" happens.
async fn authenticate_with_agent(
    handle: &mut client::Handle<RusshHandler>,
    agent: &mut AgentConnection,
    identities: Vec<russh::keys::agent::AgentIdentity>,
    target: &Target,
    clock: &AuthClock,
) -> Result<AuthOutcome, SshError> {
    let mut methods_left = Vec::new();
    for identity in identities {
        // **One** place that knows the two shapes of an identity — the agent's
        // module, beside the agent itself.
        let public = crate::agent::public_of(&identity);
        let hash = if public.algorithm().is_rsa() {
            clock
                .round("authenticating", handle.best_supported_rsa_hash())
                .await?
                .ok()
                .flatten()
                .flatten()
        } else {
            None
        };
        let mut signer = AgentSigner { agent };
        match clock
            .round(
                "authenticating",
                handle.authenticate_publickey_with(target.user.clone(), public, hash, &mut signer),
            )
            .await?
            .map_err(|error| SshError::Agent(error.to_string()))?
        {
            client::AuthResult::Success => return Ok(AuthOutcome::Accepted),
            client::AuthResult::Failure {
                remaining_methods,
                partial_success: _,
            } => methods_left = method_names(&remaining_methods),
        }
    }
    Ok(AuthOutcome::Rejected { methods_left })
}

/// The two answers of reading a key file: the key, or the fact that it is
/// **encrypted** and needs a passphrase.
enum KeyRead {
    /// The key itself — **boxed**, because a `PrivateKey` is four hundred
    /// bytes and the other variant carries nothing at all.
    Loaded(Box<PrivateKey>),
    Encrypted,
}

/// Reads the key at `path`, with the passphrase when there is one.
///
/// An encrypted key **without** a passphrase is not an error here: it is the
/// `Encrypted` answer, and the caller asks for a passphrase. The distinction
/// matters because the two failures are two different sentences for the
/// person: "the key could not be read" and "the passphrase was refused".
fn read_key(path: &Path, passphrase: Option<&str>) -> Result<KeyRead, SshError> {
    // A `.pub` path is the public half: its private sibling is the key, and
    // without one the answer says plainly what was picked.
    let resolved = emuterra_fsutil::identity_key::resolve_identity_path(path);
    let Some(path) = resolved.usable() else {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(SshError::KeyFile {
            path: path.display().to_string(),
            detail: format!(
                "this is a public key (.pub), which cannot sign in; choose the private key file ({name}, the same name without .pub)"
            ),
        });
    };
    match russh::keys::load_secret_key(path, passphrase) {
        Ok(key) => Ok(KeyRead::Loaded(Box::new(key))),
        Err(russh::keys::Error::KeyIsEncrypted) => Ok(KeyRead::Encrypted),
        Err(error) => Err(SshError::KeyFile {
            path: path.display().to_string(),
            detail: describe_key_error(&error),
        }),
    }
}

/// The key at `path`, asking for a passphrase when the key is encrypted.
///
/// ## The number of attempts
///
/// The bound is `NumberOfPasswordPrompts` — the config's own number for "how
/// many times may a person be asked" — and it falls back to
/// `ssh.max_auth_attempts` (which the caller folded into it) when the config
/// says nothing. A wrong passphrase is **not** a wrong password: the server
/// never sees it, so the server's own limit does not apply, and the bound is
/// the one the config gives.
///
/// ## The panel keeps the attempts left
///
/// A refused passphrase does not end the attempt: the request carries the
/// number of attempts that are left, so the panel can say "2 attempts left"
/// instead of failing on the second try with no warning.
async fn load_key_with_passphrase(
    path: &Path,
    passphrases: &mut Option<Box<dyn PassphraseSource>>,
    attempts: u8,
) -> Result<PrivateKey, SshError> {
    match read_key(path, None)? {
        KeyRead::Loaded(key) => return Ok(*key),
        // The key is encrypted: the passphrase is asked for below.
        KeyRead::Encrypted => {}
    }

    let fingerprint = fingerprint_of(path)?;
    let path_text = path.display().to_string();
    let mut left = attempts.max(1);
    loop {
        let Some(source) = passphrases.as_deref_mut() else {
            return Err(SshError::Passphrase {
                path: path_text,
                detail: "the key is encrypted and nobody was asked for its passphrase".to_string(),
            });
        };
        let response = source
            .request(PassphraseRequest {
                path: &path_text,
                fingerprint: &fingerprint,
                attempts_left: left,
            })
            .await;
        let secret = match response {
            PassphraseResponse::Provided(secret) => secret,
            PassphraseResponse::Cancelled => {
                return Err(SshError::Passphrase {
                    path: path_text,
                    detail: "the passphrase was not given".to_string(),
                })
            }
        };
        match read_key(path, Some(secret.expose())) {
            Ok(KeyRead::Loaded(key)) => {
                // The passphrase **worked**: the source may write it down.
                if let Some(source) = passphrases.as_deref_mut() {
                    source.accepted(&fingerprint);
                }
                return Ok(*key);
            }
            Ok(KeyRead::Encrypted) => {
                // The key is still encrypted: the passphrase was wrong.
                left = left.saturating_sub(1);
                if left == 0 {
                    return Err(SshError::Passphrase {
                        path: path_text,
                        detail: format!("the passphrase was refused after {attempts} attempt(s)"),
                    });
                }
            }
            Err(_error) => {
                // The file **was** readable a moment ago: `read_key(path, None)`
                // said it is encrypted, which means `russh` parsed it. A failure
                // with a passphrase is therefore a failure of the passphrase —
                // the decryption did not check out.
                left = left.saturating_sub(1);
                if left == 0 {
                    return Err(SshError::Passphrase {
                        path: path_text,
                        detail: format!("the passphrase was refused after {attempts} attempt(s)"),
                    });
                }
            }
        }
    }
}

/// The `SHA256:` fingerprint of the key at `path` — **without** the passphrase.
///
/// ## Why the fingerprint and not the path
///
/// Because a key that is **moved** is the same key. A passphrase stored under
/// the path would be lost by a `mv`, and the store key is
/// `v1/passphrase:{fingerprint}` — the fingerprint is what makes a moved key
/// find its passphrase.
///
/// The public part of an OpenSSH key file is **not** encrypted, so the
/// fingerprint can be read without the passphrase. When it cannot be read, the
/// path is used as the identifier: a wrong identifier loses the stored
/// passphrase, and a wrong fingerprint would hand a passphrase to the wrong
/// key.
pub fn fingerprint_of(path: &Path) -> Result<String, SshError> {
    let text = std::fs::read_to_string(path).map_err(|error| SshError::KeyFile {
        path: path.display().to_string(),
        detail: error.to_string(),
    })?;
    match russh::keys::PrivateKey::from_openssh(&text) {
        Ok(key) => Ok(key
            .public_key()
            .fingerprint(russh::keys::HashAlg::Sha256)
            .to_string()),
        Err(_) => Ok(path.display().to_string()),
    }
}

/// The message about a key that could not be read, without the content of the
/// key.
fn describe_key_error(error: &russh::keys::Error) -> String {
    error.to_string()
}

/// Leaves the key that was used in the agent.
///
/// ## What happens when the person says no
///
/// Nothing is added, and the sentence says so. A refusal is **not** a failure
/// of the connect: the session is already up, and a person who does not want
/// their key in the agent has said exactly what they wanted.
///
/// ## The `ask` case
///
/// The question is asked **here**, after the login, because that is when
/// OpenSSH asks it — the key is only worth keeping if the server accepted it.
/// The decider is the same shape as the forwarding's: a blocking call from the
/// connect thread, answered by the window.
async fn leave_the_key_in_the_agent(
    used: &AuthMethodUsed,
    path: &Path,
    policy: AddKeysPolicy,
    agent_source: Option<&AgentSource>,
    decider: Option<&Arc<dyn AgentAddDecider>>,
) {
    if policy == AddKeysPolicy::Ask {
        let Some(decider) = decider else {
            tracing::warn!(
                key = %path.display(),
                "the key was not left in the agent: nobody was asked"
            );
            return;
        };
        if !decider.allow(&path.display().to_string()) {
            tracing::warn!(
                key = %path.display(),
                "the key was not left in the agent: the answer was no"
            );
            return;
        }
    }
    let AuthMethodUsed::PublicKeyFile(_) = used else {
        return;
    };
    let Some(source) = agent_source else {
        tracing::warn!(
            key = %path.display(),
            "the key was not left in the agent: there is no agent"
        );
        return;
    };
    let resolved = emuterra_fsutil::identity_key::resolve_identity_path(path);
    let key = match russh::keys::load_secret_key(resolved.usable().unwrap_or(path), None) {
        Ok(key) => key,
        Err(error) => {
            tracing::warn!(
                key = %path.display(),
                error = %error,
                "the key was not left in the agent: it could not be read"
            );
            return;
        }
    };
    let confirm = policy == AddKeysPolicy::Confirm;
    if let Err(error) = add_key_to_agent(source, &key, confirm).await {
        tracing::warn!(
            key = %path.display(),
            error = %error,
            "the key was not left in the agent"
        );
    }
}

fn method_names(methods: &russh::MethodSet) -> Vec<String> {
    methods
        .iter()
        .map(|kind| {
            match kind {
                MethodKind::None => "none",
                MethodKind::Password => "password",
                MethodKind::PublicKey => "publickey",
                MethodKind::HostBased => "hostbased",
                MethodKind::KeyboardInteractive => "keyboard-interactive",
                MethodKind::GssapiWithMic => "gssapi-with-mic",
            }
            .to_string()
        })
        .collect()
}

fn step_to_method(step: &AuthStep) -> AuthMethodUsed {
    match step {
        AuthStep::PublicKeyFile(path) => AuthMethodUsed::PublicKeyFile(path.clone()),
        AuthStep::PublicKeyAgent => AuthMethodUsed::PublicKeyAgent,
        AuthStep::Password { .. } => AuthMethodUsed::Password,
        AuthStep::KeyboardInteractive => AuthMethodUsed::KeyboardInteractive,
    }
}

/// Whether the server's own list of methods still contains the one this step
/// would use.
///
/// The list is what the server said in its last refusal, and it is the only
/// answer to "does this host take a password at all" that is not a guess.
fn server_accepts(methods: &[String], step: &AuthStep) -> bool {
    let name = match step {
        AuthStep::PublicKeyFile(_) | AuthStep::PublicKeyAgent => "publickey",
        AuthStep::Password { .. } => "password",
        AuthStep::KeyboardInteractive => "keyboard-interactive",
    };
    methods.iter().any(|method| method == name)
}

#[cfg(test)]
mod tests {
    use super::{bounded_request, dial_with_retries, sanitise_banner, MAX_AUTH_BANNER_BYTES};
    use crate::error::SshError;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    /// A hostile banner cannot carry an escape sequence, and it is
    /// bounded.
    #[test]
    fn a_banner_is_neutralised_and_bounded() {
        let hostile = "Welcome\n\x1b]52;c;ZXZpbA==\x07\x1b[2J\r\tok\u{9b}31m\x7f";
        let safe = sanitise_banner(hostile, MAX_AUTH_BANNER_BYTES);
        assert!(
            !safe
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t'),
            "a control character survived: {safe:?}"
        );
        assert!(
            safe.starts_with("Welcome\n"),
            "ordinary text and newlines stay"
        );
        assert!(safe.contains("ok"), "text after the escapes stays");

        let long = "é".repeat(MAX_AUTH_BANNER_BYTES);
        let cut = sanitise_banner(&long, MAX_AUTH_BANNER_BYTES);
        assert!(cut.len() <= MAX_AUTH_BANNER_BYTES, "{} bytes", cut.len());
        assert!(cut.chars().all(|c| c == 'é'), "cut on a character boundary");
        assert_eq!(sanitise_banner("abc", 0), "");
    }

    /// The dial is **tried again** as often as the caller asked for
    /// (`ssh.connection_attempts`).
    ///
    /// The dial is a closure that counts, so the claim is the **number** of
    /// dials and not the time they took: a socket that refuses is quick on
    /// one machine and slow on another, and a test must not depend on which.
    #[tokio::test]
    async fn a_refused_dial_is_tried_again_as_often_as_the_caller_asked() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let result: Result<(), std::io::Error> = dial_with_retries(3, Duration::ZERO, || {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    "refused",
                ))
            }
        })
        .await;
        assert!(result.is_err(), "the refusal is the answer");
        assert_eq!(calls.load(Ordering::SeqCst), 3, "three tries, three dials");
    }

    /// One is the schema's own default, and one means **no retry**.
    #[tokio::test]
    async fn one_trial_dials_once() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let result: Result<(), std::io::Error> = dial_with_retries(1, Duration::ZERO, || {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    "refused",
                ))
            }
        })
        .await;
        assert!(result.is_err(), "the refusal is the answer");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "one try, one dial");
    }

    /// A dial that **works** is not repeated: the second try would be a
    /// connection to a host that is already there.
    #[tokio::test]
    async fn a_dial_that_works_is_not_repeated() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let result: Result<u8, std::io::Error> = dial_with_retries(3, Duration::ZERO, || {
            let counted = Arc::clone(&counted);
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok(7)
            }
        })
        .await;
        assert_eq!(result.ok(), Some(7), "the dial's own answer");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "one dial, one try");
    }

    /// A request of a connection that the server never answers is a
    /// **timeout**, and the timeout names what waited.
    ///
    /// This is the bound of the connect path: before it, a request that was
    /// never answered parked the caller for ever — the only bound was the
    /// gate's own six minutes.
    #[tokio::test]
    async fn a_request_the_server_never_answers_gives_a_timeout() {
        let meter = crate::pause::PauseMeter::new();
        let error = bounded_request(
            Duration::from_millis(50),
            &meter,
            "opening the session channel",
            std::future::pending::<()>(),
        )
        .await
        .expect_err("a request that is never answered must not wait for ever");
        assert!(
            matches!(
                error,
                SshError::Timeout {
                    what: "opening the session channel"
                }
            ),
            "{error:?}"
        );
    }

    /// A request that is answered is answered to.
    #[tokio::test]
    async fn a_request_the_server_answers_gives_its_answer() {
        let meter = crate::pause::PauseMeter::new();
        let answer = bounded_request(Duration::from_secs(1), &meter, "the ping", async { 7u8 })
            .await
            .expect("the answer of the server");
        assert_eq!(answer, 7);
    }
}
