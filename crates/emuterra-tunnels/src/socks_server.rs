//! The **SOCKS5 server** — the `-D` dynamic forward.
//!
//! ## What this module is
//!
//! The **server** half of RFC 1928 and RFC 1929: the greeting, the method
//! choice, the optional user name and password, the `CONNECT` request, the
//! reply and the bytes that follow it. The **codec** is [`crate::socks`] and
//! this module **drives** it — it opens no socket of its own and it resolves
//! no name of its own.
//!
//! ## What "sans-IO" means here, precisely
//!
//! The crate is sans-IO and this module keeps that rule: it opens **no
//! socket**, spawns **no thread**, reads **no clock** and pulls in **no
//! package**. The three things it needs from the outside are **traits**, and
//! the caller supplies them:
//!
//! * [`SocksListener`] — where the clients arrive (the socket layer's own);
//! * [`SocksOpener`] — how a channel to the target is opened (the SSH
//!   layer's own);
//! * [`SocksVerifier`] — whether a user name and a password are the ones the
//!   proxy accepts (the credential store's own).
//!
//! The rules that matter — *may this proxy listen there*, *what does a client
//! get for a wrong password*, *is a domain a name or an address* — are
//! therefore reachable without a network and without a host.
//!
//! ## The five rules
//!
//! 1. **A domain target is a name, never an address**. The bytes the client
//!    sent are passed on **as they are**; nothing here resolves them.
//!    Resolving a name here would leak it to the local resolver and would
//!    connect to the wrong network — the name belongs to the far end.
//! 2. **A `-D` proxy outside the loopback without a password is refused
//!    outright**. An open proxy into a private network is not a confirmation
//!    question: [`check_proxy_bind`] refuses it **whatever** the confirmation
//!    says, and the loopback needs nothing.
//! 3. **Only `CONNECT` is served.** `BIND` and `UDP ASSOCIATE` are parsed —
//!    a server has to recognise them to refuse them — and answered `0x07`.
//! 4. **The password is compared in constant time and never printed.** The
//!    comparison is [`constant_time_eq`], and the verifier's `Debug` says
//!    `«redacted»`.
//! 5. **A refused client is closed, not left hanging.** A wrong password, a
//!    command that is not served and a request that cannot be opened all end
//!    the connection — a client that is left waiting would be a client that
//!    believes the proxy is still thinking.
//!
//! ## The connection limit
//!
//! At most [`SocksLimits::max_connections`] clients are served at once, and
//! the **next accept waits**: the listener is not polled while the limit is
//! full, so the connection stays in the operating system's backlog instead of
//! becoming an unbounded list of sockets.

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use emuterra_session::Settings;

use crate::local::{
    is_transient_accept_error, BoxFuture, ACCEPT_BACKOFF_FIRST, ACCEPT_BACKOFF_MAX,
};
use crate::metrics::TunnelMetrics;
use crate::pump::{pump, AsyncRead, AsyncWrite, Stream};
use crate::socks::{
    encode_auth_status, encode_method_choice, encode_reply, parse_auth, parse_greeting,
    parse_request, refused_request_status, Bound, Command, Method, Parse, ReplyStatus, SocksError,
    Target,
};
use crate::state::is_loopback;

/// The largest a single SOCKS5 message can be, in bytes.
///
/// It is the **protocol's own bound** and not a limit of this program's: the
/// longest message either RFC can express is RFC 1929's sub-negotiation —
/// `VER(1) ULEN(1) UNAME(255) PLEN(1) PASSWD(255)` — which is **513** bytes.
/// A client that sends more than that is not talking SOCKS5, and the proxy
/// closes the connection instead of buffering what it sends.
pub const MAX_MESSAGE_BYTES: usize = 513;

/// The authentication a `-D` proxy asks its clients for.
///
/// The two names are the **schema's** (`tunnels.socks_auth`): `none` and
/// `password`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SocksAuth {
    /// RFC 1928 method `0x00` — **no authentication**.
    ///
    /// This is the default of a new `-D` tunnel, and it is safe **only** on
    /// the loopback: a `-D` proxy on a bind outside the loopback without a
    /// password is an open proxy, and [`check_proxy_bind`] refuses it.
    None,
    /// RFC 1929's **user name and password** sub-negotiation.
    Password,
}

impl SocksAuth {
    /// The value this authentication has in the schema.
    pub fn as_str(self) -> &'static str {
        match self {
            SocksAuth::None => "none",
            SocksAuth::Password => "password",
        }
    }

    /// The RFC 1928 method this authentication is.
    pub fn method(self) -> Method {
        match self {
            SocksAuth::None => Method::NoAuth,
            SocksAuth::Password => Method::UserPass,
        }
    }

    /// The authentication a `-D` proxy asks for, read out of the schema.
    ///
    /// The key is `tunnels.socks_auth` and this is its **first reader**. A
    /// value the schema does not know asks for a **password**: a proxy that
    /// cannot tell what it should ask for serves nobody rather than
    /// everybody.
    pub fn from_settings(settings: &Settings) -> SocksAuth {
        match settings.get_str("tunnels.socks_auth") {
            Some("none") => SocksAuth::None,
            Some("password") => SocksAuth::Password,
            // Anything else — including a key the schema does not have —
            // asks for a password.
            _ => SocksAuth::Password,
        }
    }
}

/// Whether a user name and a password are the ones a proxy accepts.
///
/// The **bytes** are the comparison's subject and not a lossy string: a
/// client that sends a byte sequence which is not valid UTF-8 must not be
/// able to match another byte sequence that is not valid UTF-8 either.
pub trait SocksVerifier: Send + Sync {
    /// Whether the credentials are the ones the proxy accepts.
    ///
    /// An implementation compares the **password in constant time** — the
    /// password is the secret, and a comparison that stops at the first
    /// difference says how much of it was right.
    fn verify(&self, user: &[u8], password: &[u8]) -> bool;
}

/// A verifier that knows **one** user name and **one** password.
///
/// The comparison is [`constant_time_eq`], so a client cannot learn the
/// password one byte at a time by timing the answer.
///
/// **The `Debug` never prints the password**: it says `«redacted»`, like
/// the codec's own `Credentials`.
pub struct SingleUserVerifier {
    user: Vec<u8>,
    password: zeroize::Zeroizing<Vec<u8>>,
}

impl SingleUserVerifier {
    /// A verifier that accepts exactly this user name and this password.
    pub fn new(user: impl Into<Vec<u8>>, password: impl Into<Vec<u8>>) -> SingleUserVerifier {
        SingleUserVerifier {
            user: user.into(),
            password: zeroize::Zeroizing::new(password.into()),
        }
    }
}

impl SocksVerifier for SingleUserVerifier {
    fn verify(&self, user: &[u8], password: &[u8]) -> bool {
        // **Both** comparisons run and their results are combined: a
        // verifier that returned early on the user name would answer
        // differently for a wrong user and a wrong password.
        let user_ok = constant_time_eq(user, &self.user);
        let password_ok = constant_time_eq(password, &self.password);
        user_ok & password_ok
    }
}

impl fmt::Debug for SingleUserVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SingleUserVerifier")
            .field("user", &String::from_utf8_lossy(&self.user))
            .field("password", &"«redacted»")
            .finish()
    }
}

/// Compare two byte strings without leaking **where** they differ.
///
/// The **lengths** are compared first: a length is not a secret here (RFC
/// 1929's own fields are one octet each), and the bytes are folded over the
/// whole of both strings, so the work does not depend on the position of the
/// first difference.
///
/// This is a **local** comparison and not a dependency: the crate pulls in no
/// package, and the credential-store-backed verifier of the core uses
/// `emuterra-secrets`'s own comparison.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut difference = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        difference |= x ^ y;
    }
    difference == 0
}

/// What opens the channel a client asked for.
///
/// The **originator** is the address of the client that asked: the SSH
/// server is told who reached the proxy, exactly as a local forward tells
/// it.
pub trait SocksOpener: Send + Sync {
    /// The stream an opened channel is.
    type Channel: Stream + Send;

    /// Open a channel to `host`:`port` for the client at `originator`.
    ///
    /// `host` is **the name the client sent** when the client sent a name:
    /// the opener passes it on and does not resolve it here.
    fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> impl Future<Output = io::Result<Self::Channel>> + Send + 'a;
}

/// Where the proxy's clients arrive.
///
/// The **address** comes with the connection: it is the originator of the
/// channel the proxy opens.
pub trait SocksListener: Send + Sync {
    /// The connection a client is.
    type Conn: Stream + Send + 'static;

    /// Accept the next client, with its address.
    fn accept(&self) -> impl Future<Output = io::Result<(Self::Conn, SocketAddr)>> + Send;
}

/// The limits the proxy keeps.
///
/// The numbers are **the caller's**: the schema owns them. The **connect
/// timeout** is the opener's: the opener opens the channel, so the opener
/// is where the timeout is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocksLimits {
    /// How many clients the proxy serves at once.
    pub max_connections: usize,
    /// How many bytes the pump's buffer holds **per direction**.
    pub pump_buffer: usize,
}

impl SocksLimits {
    /// The limits with these numbers.
    pub fn new(max_connections: usize, pump_buffer: usize) -> SocksLimits {
        SocksLimits {
            max_connections,
            pump_buffer,
        }
    }
}

/// Why a `-D` proxy's bind was refused.
///
/// The refusal **names the bind**: a person who wrote `0.0.0.0` has to be
/// told *which* bind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyBindRefusal {
    /// The bind that was refused.
    pub bind: String,
    /// Why it was refused.
    pub reason: String,
}

impl fmt::Display for ProxyBindRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)
    }
}

impl std::error::Error for ProxyBindRefusal {}

/// Whether a `-D` proxy may listen on `bind`.
///
/// * the **loopback** needs nothing — a proxy there is reachable from this
///   machine only;
/// * a bind **outside the loopback** needs the confirmation — and the
///   confirmation is the person's statement, not the warning;
/// * a bind outside the loopback **without a password** is refused
///   **outright**: an open proxy into a private network is not a question,
///   and **no confirmation changes that**.
///
/// The order matters and it is the order of the rules: the open-proxy
/// refusal is checked **before** the confirmation, because a confirmation
/// that could overrule it would make the rule a suggestion.
pub fn check_proxy_bind(
    bind: &str,
    auth: SocksAuth,
    confirmed: bool,
) -> Result<(), ProxyBindRefusal> {
    if is_loopback(bind) {
        return Ok(());
    }
    if auth == SocksAuth::None {
        return Err(ProxyBindRefusal {
            bind: bind.to_string(),
            reason: format!(
                "the bind `{bind}` is outside the loopback and the proxy asks for no password: \
                 that is an open proxy into the network, and it is refused — a confirmation does \
                 not change it"
            ),
        });
    }
    if confirmed {
        return Ok(());
    }
    Err(ProxyBindRefusal {
        bind: bind.to_string(),
        reason: format!(
            "the bind `{bind}` is outside the loopback: a proxy there is reachable from the \
             network — confirm it to go on"
        ),
    })
}

/// What went wrong with a client.
///
/// The refusals **name their field**, so a front end can tell them apart
/// without reading English.
#[derive(Debug)]
pub enum ProxyError {
    /// The client sent something this protocol does not allow.
    Protocol(SocksError),
    /// The client closed the connection in the middle of a message.
    Eof,
    /// The message was longer than the protocol allows.
    TooLong,
    /// The socket failed.
    Io(io::Error),
}

impl fmt::Display for ProxyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProxyError::Protocol(e) => write!(f, "{e}"),
            ProxyError::Eof => write!(
                f,
                "the client closed the connection in the middle of a message"
            ),
            ProxyError::TooLong => write!(
                f,
                "the message is longer than the protocol allows ({MAX_MESSAGE_BYTES} bytes)"
            ),
            ProxyError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ProxyError {}

impl From<SocksError> for ProxyError {
    fn from(e: SocksError) -> Self {
        ProxyError::Protocol(e)
    }
}

impl From<io::Error> for ProxyError {
    fn from(e: io::Error) -> Self {
        ProxyError::Io(e)
    }
}

/// The accept a proxy is waiting for.
///
/// The type is **boxed** because the proxy holds an accept and a list of
/// clients at the same time, and they are of different types.
type Accept<C> = Pin<Box<dyn Future<Output = io::Result<(C, SocketAddr)>> + Send + 'static>>;

/// How the proxy waits: a sleep the caller supplies (the crate has no clock).
pub type SleepFn = Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync>;

/// The time limits of a proxy.
///
/// * `handshake` - how long a client may take from its greeting to its
///   request; a client that is slower is dropped (a slow-loris holds a place).
/// * `connect` - how long the opener may take; a slower open is answered
///   `0x06` (TTL expired).
/// * `auth_failure_delay` - the pause before a failed login is answered;
///   it grows with the failures in a row (up to eight times), so guessing a
///   password is slow. A zero delay turns the throttle off.
///
/// A zero `handshake` or `connect` means no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocksTimeouts {
    handshake: Duration,
    connect: Duration,
    auth_failure_delay: Duration,
}

impl SocksTimeouts {
    /// The limits with these durations.
    pub fn new(handshake: Duration, connect: Duration, auth_failure_delay: Duration) -> Self {
        Self {
            handshake,
            connect,
            auth_failure_delay,
        }
    }
}

/// The timeouts together with the sleep that measures them.
struct Timing {
    limits: SocksTimeouts,
    sleep: SleepFn,
    /// Failed logins in a row, across every client of the proxy.
    failures: AtomicU32,
}

/// The reply a failed open is answered with.
pub fn reply_for_open_error(error: &io::Error) -> ReplyStatus {
    use io::ErrorKind as K;
    match error.kind() {
        K::ConnectionRefused => ReplyStatus::ConnectionRefused,
        K::TimedOut => ReplyStatus::TtlExpired,
        K::PermissionDenied => ReplyStatus::ConnectionNotAllowed,
        K::NetworkUnreachable | K::NetworkDown => ReplyStatus::NetworkUnreachable,
        K::HostUnreachable => ReplyStatus::HostUnreachable,
        _ => ReplyStatus::GeneralFailure,
    }
}

/// Runs `future` for at most `limit`; `None` when the limit came first.
async fn within<F: Future>(
    timing: Option<&Timing>,
    limit: Duration,
    future: F,
) -> Option<F::Output> {
    let Some(timing) = timing.filter(|_| !limit.is_zero()) else {
        return Some(future.await);
    };
    let mut future = std::pin::pin!(future);
    let mut timer = (timing.sleep)(limit);
    std::future::poll_fn(move |cx| {
        if let Poll::Ready(value) = future.as_mut().poll(cx) {
            return Poll::Ready(Some(value));
        }
        match timer.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// One client the proxy is serving.
type Client = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// The **SOCKS5 proxy** — the `-D` tunnel's server.
///
/// It holds the three things the server needs — the authentication, the
/// opener and the limits — and the metrics the bytes are counted in.
pub struct SocksProxy<O> {
    auth: SocksAuth,
    opener: Arc<O>,
    verifier: Option<Arc<dyn SocksVerifier>>,
    limits: SocksLimits,
    metrics: Arc<Mutex<TunnelMetrics>>,
    timing: Option<Arc<Timing>>,
}

impl<O: SocksOpener> SocksProxy<O> {
    /// A proxy that asks for `auth` and opens channels with `opener`.
    pub fn new(
        auth: SocksAuth,
        opener: O,
        limits: SocksLimits,
        metrics: Arc<Mutex<TunnelMetrics>>,
    ) -> SocksProxy<O> {
        SocksProxy {
            auth,
            opener: Arc::new(opener),
            verifier: None,
            limits,
            metrics,
            timing: None,
        }
    }

    /// The proxy that keeps these time limits, measured with `sleep`.
    ///
    /// Without it the proxy has no timeouts, no login throttle and no
    /// accept retry: a transient accept error ends the proxy as before.
    pub fn with_timeouts(mut self, limits: SocksTimeouts, sleep: SleepFn) -> SocksProxy<O> {
        self.timing = Some(Arc::new(Timing {
            limits,
            sleep,
            failures: AtomicU32::new(0),
        }));
        self
    }

    /// The proxy that checks the credentials with `verifier`.
    ///
    /// A proxy that asks for a password and has **no** verifier serves
    /// nobody: the credentials are refused and the connection is closed. That
    /// is the fail-closed answer, and it is the answer a proxy gives when its
    /// credential store cannot be reached.
    pub fn with_verifier(mut self, verifier: Arc<dyn SocksVerifier>) -> SocksProxy<O> {
        self.verifier = Some(verifier);
        self
    }

    /// The authentication this proxy asks for.
    pub fn auth(&self) -> SocksAuth {
        self.auth
    }

    /// Serve the clients that arrive on `listener`, until the listener fails.
    ///
    /// The loop is **the proxy's whole life**: it accepts a client, serves it
    /// and accepts the next one. The clients are served **at the same time**
    /// — up to [`SocksLimits::max_connections`] of them — and the next accept
    /// waits while the limit is full.
    ///
    /// The future is driven by the caller's runtime: this crate has no
    /// runtime of its own.
    pub async fn run<L>(self, listener: L) -> io::Result<()>
    where
        L: SocksListener + 'static,
        O: SocksOpener + 'static,
    {
        let listener = Arc::new(listener);
        let auth = self.auth;
        let opener = self.opener;
        let verifier = self.verifier;
        let limits = self.limits;
        let metrics = self.metrics;
        let timing = self.timing;

        // After a transient accept error: the pause, and the next pause.
        let mut backoff: Option<BoxFuture<'static, ()>> = None;
        let mut delay = ACCEPT_BACKOFF_FIRST;

        // The accept that is waiting, and the clients that are being served.
        let mut accept: Option<Accept<L::Conn>> = None;
        let mut clients: Vec<Client> = Vec::new();

        std::future::poll_fn(|cx| {
            // The clients that are done are dropped **first**: a place that
            // is free must be visible to the accept below, or the proxy
            // would sleep on an empty place until something else woke it.
            clients.retain_mut(|client| client.as_mut().poll(cx).is_pending());
            loop {
                // The next accept is armed when there is room for it: a
                // proxy at its limit does not accept, and the connection
                // waits in the backlog.
                if let Some(pause) = backoff.as_mut() {
                    if pause.as_mut().poll(cx).is_pending() {
                        break;
                    }
                    backoff = None;
                }
                if accept.is_none() && clients.len() < limits.max_connections {
                    let listener = Arc::clone(&listener);
                    accept = Some(Box::pin(async move { listener.accept().await }));
                }
                let Some(task) = accept.as_mut() else {
                    break;
                };
                match task.as_mut().poll(cx) {
                    Poll::Pending => break,
                    Poll::Ready(Err(e)) => {
                        accept = None;
                        // A transient error (an aborted handshake, no file
                        // descriptor left) is waited out; only a fatal one
                        // ends the proxy.
                        match timing.as_ref() {
                            Some(timing) if is_transient_accept_error(&e) => {
                                backoff = Some((timing.sleep)(delay));
                                delay = (delay * 2).min(ACCEPT_BACKOFF_MAX);
                                continue;
                            }
                            _ => return Poll::Ready(Err(e)),
                        }
                    }
                    Poll::Ready(Ok((conn, peer))) => {
                        accept = None;
                        delay = ACCEPT_BACKOFF_FIRST;
                        clients.push(Box::pin(serve(
                            conn,
                            peer,
                            auth,
                            Arc::clone(&opener),
                            verifier.clone(),
                            limits,
                            Arc::clone(&metrics),
                            timing.clone(),
                        )));
                        // The new client is polled **now**: a client that
                        // was never polled would never register a waker, and
                        // the proxy would sleep on a client it had already
                        // accepted.
                        let client = clients.last_mut().expect("the client was just pushed");
                        let _ = client.as_mut().poll(cx);
                    }
                }
            }
            Poll::Pending
        })
        .await
    }
}

/// Serve **one** client, from the greeting to the last byte.
///
/// The order is the protocol's own: the greeting, the method choice, the
/// credentials (when the proxy asks for them), the request, the reply and
/// then the bytes.
#[allow(clippy::too_many_arguments)] // the proxy's shared state, passed once per client
async fn serve<C, O>(
    conn: C,
    peer: SocketAddr,
    auth: SocksAuth,
    opener: Arc<O>,
    verifier: Option<Arc<dyn SocksVerifier>>,
    limits: SocksLimits,
    metrics: Arc<Mutex<TunnelMetrics>>,
    timing: Option<Arc<Timing>>,
) where
    C: Stream,
    O: SocksOpener,
{
    let (reader, writer) = conn.split();
    let mut reader = reader;
    let mut writer = writer;
    // The bytes that were read ahead of the message that is being parsed.
    let mut ahead: Vec<u8> = Vec::new();

    // 1-5. The handshake, within the handshake timeout.
    let handshake_limit = timing
        .as_ref()
        .map_or(Duration::ZERO, |t| t.limits.handshake);
    let negotiated = within(
        timing.as_deref(),
        handshake_limit,
        negotiate(
            &mut reader,
            &mut writer,
            &mut ahead,
            auth,
            verifier.as_deref(),
            timing.as_deref(),
        ),
    )
    .await;
    let request = match negotiated {
        Some(Negotiated::Request(request)) => request,
        Some(Negotiated::BadLogin) => {
            // The failed login is answered **late**, and later the more
            // often it fails.
            if let Some(timing) = timing.as_deref() {
                let strikes = timing
                    .failures
                    .fetch_add(1, Ordering::Relaxed)
                    .saturating_add(1);
                let pause = timing.limits.auth_failure_delay * strikes.min(8);
                if !pause.is_zero() {
                    (timing.sleep)(pause).await;
                }
            }
            let _ = write_all(&mut writer, &encode_auth_status(false)).await;
            return;
        }
        Some(Negotiated::Closed) | None => return,
    };

    // 6. The target: a **name** when the client sent a name, and never
    //    resolved here.
    let host = target_name(&request.target);
    let connect_limit = timing.as_ref().map_or(Duration::ZERO, |t| t.limits.connect);
    let opened = within(
        timing.as_deref(),
        connect_limit,
        opener.open(&host, request.port, peer),
    )
    .await;
    let channel = match opened {
        Some(Ok(channel)) => channel,
        failed => {
            let status = match failed {
                Some(Err(error)) => reply_for_open_error(&error),
                _ => ReplyStatus::TtlExpired,
            };
            let _ = write_all(&mut writer, &encode_reply(status, &Bound::unspecified())).await;
            return;
        }
    };

    // 7. The reply, and then the bytes.
    if write_all(
        &mut writer,
        &encode_reply(ReplyStatus::Succeeded, &Bound::unspecified()),
    )
    .await
    .is_err()
    {
        return;
    }

    // The bytes that were read ahead belong to the client and not to the
    // handshake: they are the first bytes of the tunnel and they are not
    // lost.
    let reader = Buffered::new(reader, ahead);
    let outcome = pump(
        Split::new(reader, writer),
        channel,
        limits.pump_buffer,
        |_direction, _held| {},
    )
    .await;

    // The traffic is in the outcome; the callback only ever said how many
    // bytes the pump was holding.
    let mut metrics = metrics.lock().unwrap_or_else(|e| e.into_inner());
    metrics.record_out(outcome.a_to_b);
    metrics.record_in(outcome.b_to_a);
}

/// How the handshake ended.
enum Negotiated {
    /// A `CONNECT` request to serve.
    Request(crate::socks::Request),
    /// The credentials were wrong; the answer is the caller's (it is throttled).
    BadLogin,
    /// The connection is finished (it was answered, or it broke).
    Closed,
}

/// Steps 1 to 5 of [`serve`]: greeting, method, credentials, request.
async fn negotiate<R, W>(
    reader: &mut R,
    writer: &mut W,
    ahead: &mut Vec<u8>,
    auth: SocksAuth,
    verifier: Option<&dyn SocksVerifier>,
    timing: Option<&Timing>,
) -> Negotiated
where
    R: AsyncRead + Send,
    W: AsyncWrite + Send,
{
    // 1. The greeting (RFC 1928 §3).
    let Ok(greeting) = read_message(reader, ahead, parse_greeting).await else {
        return Negotiated::Closed;
    };

    // 2. The method choice: the one the proxy asks for, or `0xFF`.
    let method = auth.method();
    if !greeting.offers(method) {
        let _ = write_all(writer, &encode_method_choice(Method::Other(0xFF))).await;
        return Negotiated::Closed;
    }
    if write_all(writer, &encode_method_choice(method))
        .await
        .is_err()
    {
        return Negotiated::Closed;
    }

    // 3. The credentials (RFC 1929 §2), when the proxy asks for them.
    if auth == SocksAuth::Password {
        let Ok(credentials) = read_message(reader, ahead, parse_auth).await else {
            return Negotiated::Closed;
        };
        // A proxy with no verifier serves nobody.
        let accepted = verifier.is_some_and(|verifier| {
            verifier.verify(credentials.username(), credentials.password())
        });
        if !accepted {
            return Negotiated::BadLogin;
        }
        if let Some(timing) = timing {
            timing.failures.store(0, Ordering::Relaxed);
        }
        if write_all(writer, &encode_auth_status(true)).await.is_err() {
            return Negotiated::Closed;
        }
    }

    // 4. The request (RFC 1928 §4).
    let Ok(request) = read_message(reader, ahead, parse_request).await else {
        return Negotiated::Closed;
    };

    // 5. `CONNECT` only: `BIND` and `UDP ASSOCIATE` are answered `0x07`, and a
    // request for port 0 is answered `0x02` and never opened (SEC-A-8).
    if let Some(status) = refused_request_status(&request) {
        let _ = write_all(writer, &encode_reply(status, &Bound::unspecified())).await;
        return Negotiated::Closed;
    }
    debug_assert_eq!(request.command, Command::Connect);
    Negotiated::Request(request)
}

/// The name the target is passed on as.
///
/// A **domain** is the bytes the client sent — never resolved, never turned
/// into an address. An IPv4 and an IPv6 address are written out as the
/// addresses they are.
fn target_name(target: &Target) -> String {
    match target {
        Target::V4(octets) => Ipv4Addr::from(*octets).to_string(),
        Target::V6(octets) => Ipv6Addr::from(*octets).to_string(),
        Target::Domain(name) => String::from_utf8_lossy(name).into_owned(),
    }
}

/// Read one message off the wire.
///
/// The bytes are read **into a bounded buffer**: a message is at most
/// [`MAX_MESSAGE_BYTES`] long, and a client that sends more than that is not
/// talking SOCKS5. The bytes that were read ahead of the message are **kept**
/// in `ahead` and belong to the next message — a client that sends its
/// greeting, its request and its first payload in one go loses nothing.
async fn read_message<R, T>(
    reader: &mut R,
    ahead: &mut Vec<u8>,
    parse: impl Fn(&[u8]) -> Parse<T>,
) -> Result<T, ProxyError>
where
    R: AsyncRead + Send,
{
    loop {
        match parse(ahead.as_slice()) {
            Ok(Some((value, used))) => {
                ahead.drain(..used);
                return Ok(value);
            }
            // **Need more bytes** — not an error: the codec says so with
            // `Ok(None)` and nothing past the end was read.
            Ok(None) => {}
            Err(e) => return Err(ProxyError::Protocol(e)),
        }
        if ahead.len() > MAX_MESSAGE_BYTES {
            return Err(ProxyError::TooLong);
        }
        let mut chunk = [0u8; 256];
        let read = reader.read(&mut chunk).await?;
        if read == 0 {
            return Err(ProxyError::Eof);
        }
        ahead.extend_from_slice(&chunk[..read]);
    }
}

/// Write every byte, or say that it could not.
async fn write_all<W>(writer: &mut W, mut bytes: &[u8]) -> io::Result<()>
where
    W: AsyncWrite + Send,
{
    while !bytes.is_empty() {
        let written = writer.write(bytes).await?;
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "the write half accepted no bytes",
            ));
        }
        bytes = &bytes[written..];
    }
    Ok(())
}

/// A stream whose two halves are **already split**.
///
/// The handshake reads and writes on one connection, and the pump needs the
/// two halves apart — this is the adapter between the two.
pub struct Split<R, W> {
    reader: R,
    writer: W,
}

impl<R, W> Split<R, W> {
    /// A stream of this reader and this writer.
    pub fn new(reader: R, writer: W) -> Split<R, W> {
        Split { reader, writer }
    }
}

impl<R, W> Stream for Split<R, W>
where
    R: AsyncRead + Send,
    W: AsyncWrite + Send,
{
    type Reader = R;
    type Writer = W;

    fn split(self) -> (R, W) {
        (self.reader, self.writer)
    }
}

/// A reader that hands out the bytes that were **read ahead** first.
///
/// The handshake may have read past the end of its message — a client that
/// sends its greeting, its request and its first payload in one go. Those
/// bytes are the tunnel's and not the handshake's, so they are served first
/// and the reader behind them is only read once they are gone.
pub struct Buffered<R> {
    inner: R,
    ahead: Vec<u8>,
    at: usize,
}

impl<R> Buffered<R> {
    /// A reader that serves `ahead` before it reads from `inner`.
    pub fn new(inner: R, ahead: Vec<u8>) -> Buffered<R> {
        Buffered {
            inner,
            ahead,
            at: 0,
        }
    }
}

impl<R> AsyncRead for Buffered<R>
where
    R: AsyncRead + Send,
{
    async fn read<'a>(&'a mut self, buf: &'a mut [u8]) -> io::Result<usize> {
        if self.at < self.ahead.len() {
            let left = self.ahead.len() - self.at;
            let taken = left.min(buf.len());
            buf[..taken].copy_from_slice(&self.ahead[self.at..self.at + taken]);
            self.at += taken;
            return Ok(taken);
        }
        self.inner.read(buf).await
    }
}
