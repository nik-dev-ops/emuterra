//! The **SOCKS5 server**, as tests.
//!
//! The tests speak SOCKS5 over a **real socket on the loopback** — the
//! proxy's rules are about a socket, and a fake one would not prove that the
//! bytes cross. There is **no SSH, no host and no name resolution**: the
//! "server" is a loopback echo server, and the opener is a fake that records
//! what the client asked for.
//!
//! The byte strings are written out **by hand** from RFC 1928 and RFC 1929
//! and not built by the crate's own encoder: a test that builds its input
//! with the encoder proves that the encoder agrees with itself.
//!
//! Five claims:
//!
//! 1. `a_proxy_carries_the_bytes_to_the_target`
//! 2. `a_domain_target_reaches_the_server_as_a_name`
//! 3. `a_wrong_password_is_refused_and_the_socket_closed`
//! 4. `an_unsupported_command_is_answered_and_closed`
//! 5. `an_open_proxy_on_a_network_bind_is_refused`

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_tunnels::pump::{AsyncRead, AsyncWrite, Stream};
use emuterra_tunnels::socks_server::{
    check_proxy_bind, SingleUserVerifier, SocksAuth, SocksLimits, SocksListener, SocksOpener,
    SocksProxy, SocksVerifier,
};
use emuterra_tunnels::TunnelMetrics;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Every wait in this file is bounded: a test that hangs is a test that says
/// nothing.
const BOUND: Duration = Duration::from_secs(10);

/// How long a client waits for an answer that must **not** come.
///
/// The wait is bounded and it is short: the claim is that the proxy does not
/// answer while its only place is taken, and a test that waits for the whole
/// bound to be sure would make the suite slow for nothing.
const SILENCE: Duration = Duration::from_millis(300);

// ── the crate's traits over `tokio`'s halves ─────────────────────────────────

/// The read half of a TCP stream, as the crate's [`AsyncRead`].
struct HalfReader(tokio::net::tcp::OwnedReadHalf);

impl AsyncRead for HalfReader {
    fn read<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        <tokio::net::tcp::OwnedReadHalf as AsyncReadExt>::read(&mut self.0, buf)
    }
}

/// The write half of a TCP stream, as the crate's [`AsyncWrite`].
struct HalfWriter(tokio::net::tcp::OwnedWriteHalf);

impl AsyncWrite for HalfWriter {
    fn write<'a>(
        &'a mut self,
        buf: &'a [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        <tokio::net::tcp::OwnedWriteHalf as AsyncWriteExt>::write(&mut self.0, buf)
    }

    fn shutdown_write<'a>(&'a mut self) -> impl Future<Output = io::Result<()>> + Send + 'a {
        <tokio::net::tcp::OwnedWriteHalf as AsyncWriteExt>::shutdown(&mut self.0)
    }
}

/// A TCP connection, as the crate's [`Stream`].
struct TcpConn(TcpStream);

impl Stream for TcpConn {
    type Reader = HalfReader;
    type Writer = HalfWriter;

    fn split(self) -> (HalfReader, HalfWriter) {
        let (reader, writer) = self.0.into_split();
        (HalfReader(reader), HalfWriter(writer))
    }
}

// ── the listener and the opener ──────────────────────────────────────────────

/// A loopback listener, as the crate's [`SocksListener`].
struct Loopback {
    inner: TcpListener,
}

impl SocksListener for Loopback {
    type Conn = TcpConn;

    async fn accept(&self) -> io::Result<(TcpConn, SocketAddr)> {
        let (stream, peer) = self.inner.accept().await?;
        Ok((TcpConn(stream), peer))
    }
}

/// What a client asked the proxy to open.
#[derive(Debug, Clone)]
struct Call {
    /// The host the client named — a **name** when the client sent a name.
    host: String,
    /// The port the client asked for.
    port: u16,
    /// The client that asked.
    originator: SocketAddr,
}

/// The fake opener: it records the request and opens the echo server.
struct Opener {
    calls: Arc<Mutex<Vec<Call>>>,
    target: SocketAddr,
}

impl SocksOpener for Opener {
    type Channel = TcpConn;

    async fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> io::Result<TcpConn> {
        {
            let mut calls = self.calls.lock().expect("the calls are not poisoned");
            calls.push(Call {
                host: host.to_string(),
                port,
                originator,
            });
        }
        let stream = TcpStream::connect(self.target).await?;
        Ok(TcpConn(stream))
    }
}

/// A verifier that accepts one user name and one password.
fn verifier(user: &str, password: &str) -> Arc<dyn SocksVerifier> {
    Arc::new(SingleUserVerifier::new(
        user.as_bytes(),
        password.as_bytes(),
    ))
}

// ── the fixtures ─────────────────────────────────────────────────────────────

/// A loopback echo server, and its address.
async fn echo_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the loopback listener binds");
    let address = listener.local_addr().expect("the listener has an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                loop {
                    match stream.read(&mut buffer).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => {
                            if stream.write_all(&buffer[..read]).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    });
    address
}

/// A proxy that is already serving, with the calls it made.
///
/// The proxy's future is **dropped** when the test ends, and the listener is
/// on the loopback on port `0` — the operating system picks the port and the
/// socket is closed with the test.
struct Running {
    address: SocketAddr,
    calls: Arc<Mutex<Vec<Call>>>,
    metrics: Arc<Mutex<TunnelMetrics>>,
}

impl Running {
    /// The calls the opener recorded.
    fn calls(&self) -> Vec<Call> {
        self.calls
            .lock()
            .expect("the calls are not poisoned")
            .clone()
    }
}

/// Start a proxy in front of the echo server.
async fn serving(
    auth: SocksAuth,
    verifier: Option<Arc<dyn SocksVerifier>>,
    limits: SocksLimits,
) -> Running {
    let target = echo_server().await;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let metrics = Arc::new(Mutex::new(TunnelMetrics::new()));

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the loopback listener binds");
    let address = listener.local_addr().expect("the listener has an address");

    let opener = Opener {
        calls: Arc::clone(&calls),
        target,
    };
    let proxy = SocksProxy::new(auth, opener, limits, Arc::clone(&metrics));
    let proxy = match verifier {
        Some(verifier) => proxy.with_verifier(verifier),
        None => proxy,
    };
    tokio::spawn(proxy.run(Loopback { inner: listener }));

    Running {
        address,
        calls,
        metrics,
    }
}

/// A client that connects to the proxy.
async fn client(address: SocketAddr) -> TcpStream {
    tokio::time::timeout(BOUND, TcpStream::connect(address))
        .await
        .expect("the proxy accepts within the bound")
        .expect("the connection is made")
}

/// The greeting and the method choice, written out by hand (RFC 1928 §3).
///
/// `VER(1) NMETHODS(1) METHODS(NMETHODS)`, and the answer is
/// `VER(1) METHOD(1)`.
async fn greet(stream: &mut TcpStream, methods: &[u8]) -> Vec<u8> {
    let mut greeting = vec![0x05u8, methods.len() as u8];
    greeting.extend_from_slice(methods);
    stream
        .write_all(&greeting)
        .await
        .expect("the greeting is written");

    let mut answer = [0u8; 2];
    tokio::time::timeout(BOUND, stream.read_exact(&mut answer))
        .await
        .expect("the method choice arrives within the bound")
        .expect("the method choice is read");
    answer.to_vec()
}

/// The request and the reply, written out by hand.
///
/// The reply is always ten bytes here: the proxy answers with an IPv4
/// address, and the RFC's reply carries one.
async fn request(stream: &mut TcpStream, command: u8, atyp: u8, addr: &[u8], port: u16) -> Vec<u8> {
    let mut bytes = vec![0x05u8, command, 0x00, atyp];
    bytes.extend_from_slice(addr);
    bytes.extend_from_slice(&port.to_be_bytes());
    stream
        .write_all(&bytes)
        .await
        .expect("the request is written");

    let mut reply = vec![0u8; 10];
    tokio::time::timeout(BOUND, stream.read_exact(&mut reply))
        .await
        .expect("the reply arrives within the bound")
        .expect("the reply is read");
    reply
}

/// The sub-negotiation of RFC 1929 §2, written out by hand.
async fn subnegotiate(stream: &mut TcpStream, user: &[u8], password: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x01u8, user.len() as u8];
    bytes.extend_from_slice(user);
    bytes.push(password.len() as u8);
    bytes.extend_from_slice(password);
    stream
        .write_all(&bytes)
        .await
        .expect("the sub-negotiation is written");

    let mut status = [0u8; 2];
    tokio::time::timeout(BOUND, stream.read_exact(&mut status))
        .await
        .expect("the status arrives within the bound")
        .expect("the status is read");
    status.to_vec()
}

/// Whether the proxy closed the connection.
///
/// A closed socket is an **EOF** and not an error: the client asked and the
/// proxy answered by hanging up.
async fn closed(stream: &mut TcpStream) -> bool {
    let mut buffer = [0u8; 1];
    match tokio::time::timeout(BOUND, stream.read(&mut buffer)).await {
        Ok(Ok(0)) => true,
        Ok(Ok(_)) => false,
        Ok(Err(_)) => true,
        Err(_) => false,
    }
}

// ── the claims ───────────────────────────────────────────────────────────────

/// The bytes cross the proxy and come back.
///
/// The whole path: the greeting, the method choice, the request, the reply
/// and then the bytes themselves — in **both** directions, through the
/// channel the opener opened.
#[tokio::test]
async fn a_proxy_carries_the_bytes_to_the_target() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    let choice = greet(&mut client, &[0x00]).await;
    assert_eq!(
        choice,
        vec![0x05, 0x00],
        "the proxy chose the method the client offered"
    );

    let reply = request(&mut client, 0x01, 0x01, &[127, 0, 0, 1], 8080).await;
    assert_eq!(
        reply[1], 0x00,
        "the reply says the connection was made: {reply:02x?}"
    );

    client
        .write_all(b"hello proxy")
        .await
        .expect("the payload is written");
    let mut echoed = [0u8; 11];
    tokio::time::timeout(BOUND, client.read_exact(&mut echoed))
        .await
        .expect("the echo arrives within the bound")
        .expect("the echo is read");
    assert_eq!(&echoed, b"hello proxy", "the bytes came back");

    // The target's address is the one the client asked for.
    let calls = running.calls();
    assert_eq!(calls.len(), 1, "the opener was asked once");
    assert_eq!(calls[0].host, "127.0.0.1");
    assert_eq!(calls[0].port, 8080);
    assert_eq!(
        calls[0].originator.port(),
        client
            .local_addr()
            .expect("the client has an address")
            .port(),
        "the originator is the client that asked"
    );

    // The client's write half is closed, so the tunnel ends and the traffic
    // is counted.
    client.shutdown().await.expect("the client hangs up");
    let metrics = Arc::clone(&running.metrics);
    tokio::time::timeout(BOUND, async {
        loop {
            if metrics
                .lock()
                .expect("the metrics are not poisoned")
                .bytes_out()
                > 0
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the traffic is counted within the bound");
    let metrics = metrics.lock().expect("the metrics are not poisoned");
    assert_eq!(
        metrics.bytes_out(),
        11,
        "the bytes that went out are counted"
    );
    assert_eq!(metrics.bytes_in(), 11, "the bytes that came in are counted");
}

/// A **domain** reaches the server as a **name**.
///
/// The client sent a name and the opener recorded that name. A proxy that
/// resolved the name here would have handed the opener an address — and would
/// have leaked the name to the local resolver on the way.
#[tokio::test]
async fn a_domain_target_reaches_the_server_as_a_name() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    greet(&mut client, &[0x00]).await;

    // `ATYP = 0x03` is a domain: the length byte, the name, the port.
    let name = b"example.internal";
    let mut bytes = vec![0x05u8, 0x01, 0x00, 0x03, name.len() as u8];
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(&443u16.to_be_bytes());
    client
        .write_all(&bytes)
        .await
        .expect("the request is written");
    let mut reply = vec![0u8; 10];
    tokio::time::timeout(BOUND, client.read_exact(&mut reply))
        .await
        .expect("the reply arrives within the bound")
        .expect("the reply is read");
    assert_eq!(reply[1], 0x00, "the connection was made");

    let calls = running.calls();
    assert_eq!(calls.len(), 1, "the opener was asked once");
    assert_eq!(
        calls[0].host, "example.internal",
        "the server is given the name the client sent"
    );
    assert_eq!(calls[0].port, 443);
    assert!(
        calls[0].host.parse::<IpAddr>().is_err(),
        "the name was not resolved here: {}",
        calls[0].host
    );
}

/// A wrong password is refused and the socket is closed.
///
/// The two halves are the claim: the **refusal** (RFC 1929's `0x01`) and the
/// **close**. A proxy that refused the password and left the client waiting
/// would be a proxy that answers "no" by silence.
#[tokio::test]
async fn a_wrong_password_is_refused_and_the_socket_closed() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(
        SocksAuth::Password,
        Some(verifier("user", "secret")),
        SocksLimits::new(4, 4096),
    )
    .await;

    let mut client = client(running.address).await;
    let choice = greet(&mut client, &[0x02]).await;
    assert_eq!(
        choice,
        vec![0x05, 0x02],
        "the proxy chose the user name and password method"
    );

    let status = subnegotiate(&mut client, b"user", b"wrong!").await;
    assert_eq!(
        status,
        vec![0x01, 0x01],
        "the sub-negotiation is refused (RFC 1929's version byte and failure)"
    );

    assert!(
        closed(&mut client).await,
        "the proxy closed the connection after the refusal"
    );
    assert!(
        running.calls().is_empty(),
        "the opener was never asked: the client never got that far"
    );
}

/// A command that is not served is answered and the socket is closed.
///
/// `BIND` is parsed — a server has to recognise it to refuse it — and
/// answered `0x07` (*command not supported*). The client is then closed: a
/// proxy that forwarded a `BIND` would be a service on the network.
#[tokio::test]
async fn an_unsupported_command_is_answered_and_closed() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    greet(&mut client, &[0x00]).await;

    // `CMD = 0x02` is `BIND`.
    let reply = request(&mut client, 0x02, 0x01, &[127, 0, 0, 1], 8080).await;
    assert_eq!(
        reply[1], 0x07,
        "the reply is the RFC's own 'command not supported': {reply:02x?}"
    );

    assert!(
        closed(&mut client).await,
        "the proxy closed the connection after the refusal"
    );
    assert!(
        running.calls().is_empty(),
        "the opener was never asked: a BIND is not forwarded"
    );
}

/// SEC-A-8: a `CONNECT` to port 0 is answered `0x02` and never opened.
#[tokio::test]
async fn a_connect_to_port_zero_is_refused_and_never_opened() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    greet(&mut client, &[0x00]).await;

    let reply = request(&mut client, 0x01, 0x01, &[127, 0, 0, 1], 0).await;
    assert_eq!(reply[1], 0x02, "connection not allowed: {reply:02x?}");
    assert!(closed(&mut client).await, "the proxy closed the connection");
    assert!(
        running.calls().is_empty(),
        "the opener was never asked: port 0 is not forwarded"
    );
}

/// A proxy on a bind outside the loopback **without a password** is refused.
///
/// A confirmation that could overrule the
/// open-proxy refusal makes this test red. The rule is not a question — an
/// open proxy into a private network is refused outright.
#[test]
fn an_open_proxy_on_a_network_bind_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    assert!(
        check_proxy_bind("127.0.0.1", SocksAuth::None, false).is_ok(),
        "the loopback needs nothing"
    );
    assert!(
        check_proxy_bind("::1", SocksAuth::None, false).is_ok(),
        "the loopback needs nothing, in either spelling"
    );

    let refused = check_proxy_bind("0.0.0.0", SocksAuth::None, false)
        .expect_err("an open proxy on the network is refused");
    assert!(
        refused.reason.contains("0.0.0.0"),
        "the refusal names the bind: {refused}"
    );

    let confirmed = check_proxy_bind("0.0.0.0", SocksAuth::None, true)
        .expect_err("a confirmation does not make an open proxy acceptable");
    assert_eq!(
        confirmed.reason, refused.reason,
        "the confirmation changes nothing: the refusal is the same one"
    );

    // With a password the bind is the ordinary question: the confirmation is
    // what allows it.
    assert!(
        check_proxy_bind("0.0.0.0", SocksAuth::Password, true).is_ok(),
        "a proxy with a password may be exposed when the person says so"
    );
    assert!(
        check_proxy_bind("0.0.0.0", SocksAuth::Password, false).is_err(),
        "and it needs the confirmation"
    );
}

// ── the rest of the rules ────────────────────────────────────────────────────

/// The authentication is read out of the schema.
///
/// `tunnels.socks_auth` is the key, and the value the person wrote is the
/// value the proxy asks for.
#[test]
fn the_socks_auth_is_read_from_the_schema() {
    let _watch = emuterra_tunnels::stall::watch();
    let settings = Settings::default();
    assert_eq!(
        SocksAuth::from_settings(&settings),
        SocksAuth::None,
        "the schema's own default for `tunnels.socks_auth`"
    );

    let mut settings = Settings::default();
    settings
        .set("tunnels.socks_auth", "password")
        .expect("the key is in the schema");
    assert_eq!(
        SocksAuth::from_settings(&settings),
        SocksAuth::Password,
        "the value the person wrote is the value the proxy asks for"
    );
}

/// A client that offers no method the proxy accepts is told so.
///
/// RFC 1928's own answer is `0xFF` — *no acceptable methods* — and the
/// connection is closed.
#[tokio::test]
async fn a_client_that_offers_no_method_is_told_so() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    // `0x01` is GSSAPI — a method this proxy does not speak.
    let choice = greet(&mut client, &[0x01]).await;
    assert_eq!(
        choice,
        vec![0x05, 0xFF],
        "the RFC's own 'no acceptable methods'"
    );
    assert!(closed(&mut client).await, "and the connection is closed");
}

/// A client that offers **no** method at all is refused the same way.
#[tokio::test]
async fn a_client_with_no_methods_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    let choice = greet(&mut client, &[]).await;
    assert_eq!(choice, vec![0x05, 0xFF]);
    assert!(closed(&mut client).await);
}

/// The right password gets the client through.
///
/// The other half of the refusal: a proxy that refused every password would
/// pass the test above.
#[tokio::test]
async fn the_right_password_is_accepted() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(
        SocksAuth::Password,
        Some(verifier("user", "secret")),
        SocksLimits::new(4, 4096),
    )
    .await;

    let mut client = client(running.address).await;
    let choice = greet(&mut client, &[0x02]).await;
    assert_eq!(choice, vec![0x05, 0x02]);

    let status = subnegotiate(&mut client, b"user", b"secret").await;
    assert_eq!(
        status,
        vec![0x01, 0x00],
        "the sub-negotiation is accepted (RFC 1929's version byte and success)"
    );

    let reply = request(&mut client, 0x01, 0x01, &[127, 0, 0, 1], 8080).await;
    assert_eq!(reply[1], 0x00, "and the connection is made");
}

/// A proxy that asks for a password and has **no** verifier serves nobody.
///
/// The fail-closed answer: the credentials are refused and the connection is
/// closed, and the opener is never asked.
#[tokio::test]
async fn a_proxy_without_a_verifier_serves_nobody() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::Password, None, SocksLimits::new(4, 4096)).await;

    let mut client = client(running.address).await;
    let choice = greet(&mut client, &[0x02]).await;
    assert_eq!(choice, vec![0x05, 0x02]);

    let status = subnegotiate(&mut client, b"user", b"secret").await;
    assert_eq!(status, vec![0x01, 0x01], "the credentials are refused");
    assert!(closed(&mut client).await);
    assert!(running.calls().is_empty());
}

/// The proxy serves **two** clients at the same time.
///
/// A proxy that served one client at a time would be a proxy where a client
/// that keeps its connection open locks everybody else out.
#[tokio::test]
async fn the_proxy_serves_two_clients_at_the_same_time() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(4, 4096)).await;

    let mut first = client(running.address).await;
    let mut second = client(running.address).await;

    greet(&mut first, &[0x00]).await;
    greet(&mut second, &[0x00]).await;

    // Both are through the handshake and both are waiting for their bytes.
    let reply = request(&mut first, 0x01, 0x01, &[127, 0, 0, 1], 8080).await;
    assert_eq!(reply[1], 0x00);
    let reply = request(&mut second, 0x01, 0x01, &[127, 0, 0, 1], 8081).await;
    assert_eq!(reply[1], 0x00);

    first
        .write_all(b"one")
        .await
        .expect("the payload is written");
    second
        .write_all(b"two")
        .await
        .expect("the payload is written");

    let mut echoed = [0u8; 3];
    tokio::time::timeout(BOUND, first.read_exact(&mut echoed))
        .await
        .expect("the echo arrives within the bound")
        .expect("the echo is read");
    assert_eq!(&echoed, b"one");
    tokio::time::timeout(BOUND, second.read_exact(&mut echoed))
        .await
        .expect("the echo arrives within the bound")
        .expect("the echo is read");
    assert_eq!(&echoed, b"two");
}

/// The connection limit holds the next accept.
///
/// The proxy serves one client at a time here, and the second client waits
/// in the backlog until the first is done. The claim is made twice: the
/// second client gets **no** answer while the place is taken, and it gets
/// its answer once the first client is gone.
#[tokio::test]
async fn the_connection_limit_holds_the_next_accept() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = serving(SocksAuth::None, None, SocksLimits::new(1, 4096)).await;

    let mut first = client(running.address).await;
    greet(&mut first, &[0x00]).await;

    let mut second = client(running.address).await;
    let greeting = vec![0x05u8, 0x01, 0x00];
    second
        .write_all(&greeting)
        .await
        .expect("the greeting is written");

    // While the only place is taken, the second client is not served.
    let mut answer = [0u8; 2];
    let silent = tokio::time::timeout(SILENCE, second.read_exact(&mut answer)).await;
    assert!(
        silent.is_err(),
        "the proxy did not answer while its only place was taken"
    );

    // The first client is gone: the second one is served now.
    drop(first);
    let mut answer = [0u8; 2];
    tokio::time::timeout(BOUND, second.read_exact(&mut answer))
        .await
        .expect("the method choice arrives once the place is free")
        .expect("the method choice is read");
    assert_eq!(answer.to_vec(), vec![0x05, 0x00]);
}

/// The password is never printed.
///
/// The verifier's `Debug` says `«redacted»`, like the codec's own
/// `Credentials`: a derived `Debug` would put the password into a test
/// failure and into a log line.
#[test]
fn the_password_is_not_in_the_debug_output() {
    let _watch = emuterra_tunnels::stall::watch();
    let verifier = SingleUserVerifier::new("user", "hunter2");
    let printed = format!("{verifier:?}");
    assert!(
        !printed.contains("hunter2"),
        "the password is not printed: {printed}"
    );
    assert!(
        printed.contains("«redacted»"),
        "and the output says so: {printed}"
    );
}

// ── timeouts, throttling, accept retries and reply codes ──

use emuterra_tunnels::local::BoxFuture;
use emuterra_tunnels::socks_server::{reply_for_open_error, SocksTimeouts};

fn tokio_sleep() -> Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync> {
    Arc::new(|delay| Box::pin(tokio::time::sleep(delay)))
}

/// An opener that fails with one error, or never answers.
struct FailingOpener {
    error: Option<io::ErrorKind>,
}

impl SocksOpener for FailingOpener {
    type Channel = TcpConn;

    async fn open<'a>(&'a self, _: &'a str, _: u16, _: SocketAddr) -> io::Result<TcpConn> {
        match self.error {
            Some(kind) => Err(io::Error::new(kind, "the open failed")),
            None => std::future::pending().await,
        }
    }
}

async fn serve_with<O: SocksOpener + 'static>(
    opener: O,
    auth: SocksAuth,
    timeouts: SocksTimeouts,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("address");
    let metrics = Arc::new(Mutex::new(TunnelMetrics::new()));
    let proxy = SocksProxy::new(auth, opener, SocksLimits::new(4, 4096), metrics)
        .with_verifier(verifier("user", "secret"))
        .with_timeouts(timeouts, tokio_sleep());
    tokio::spawn(proxy.run(Loopback { inner: listener }));
    address
}

fn quick() -> SocksTimeouts {
    SocksTimeouts::new(
        Duration::from_millis(300),
        Duration::from_millis(300),
        Duration::from_millis(0),
    )
}

#[test]
fn open_errors_map_to_the_rfc_1928_codes() {
    use io::ErrorKind as K;
    let code = |kind| reply_for_open_error(&io::Error::new(kind, "x")).to_byte();
    assert_eq!(code(K::ConnectionRefused), 0x05);
    assert_eq!(code(K::TimedOut), 0x06);
    assert_eq!(code(K::PermissionDenied), 0x02);
    assert_eq!(code(K::NetworkUnreachable), 0x03);
    assert_eq!(code(K::HostUnreachable), 0x04);
    assert_eq!(code(K::Other), 0x01);
}

#[tokio::test]
async fn a_refused_connect_is_answered_0x05() {
    let address = serve_with(
        FailingOpener {
            error: Some(io::ErrorKind::ConnectionRefused),
        },
        SocksAuth::None,
        quick(),
    )
    .await;
    let mut client = client(address).await;
    greet(&mut client, &[0x00]).await;
    let reply = request(&mut client, 0x01, 0x01, &[127, 0, 0, 1], 9).await;
    assert_eq!(reply[1], 0x05);
}

#[tokio::test]
async fn a_connect_that_never_answers_times_out_with_0x06() {
    let address = serve_with(FailingOpener { error: None }, SocksAuth::None, quick()).await;
    let mut client = client(address).await;
    greet(&mut client, &[0x00]).await;
    let reply = request(&mut client, 0x01, 0x01, &[127, 0, 0, 1], 9).await;
    assert_eq!(reply[1], 0x06);
}

#[tokio::test]
async fn a_silent_client_is_dropped_after_the_handshake_timeout() {
    let address = serve_with(FailingOpener { error: None }, SocksAuth::None, quick()).await;
    let mut client = client(address).await;
    let started = std::time::Instant::now();
    assert!(
        closed(&mut client).await,
        "the proxy hangs up on a silent client"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_failed_login_is_throttled() {
    let timeouts = SocksTimeouts::new(
        Duration::from_secs(5),
        Duration::from_secs(5),
        Duration::from_millis(250),
    );
    let address = serve_with(FailingOpener { error: None }, SocksAuth::Password, timeouts).await;
    let mut client = client(address).await;
    greet(&mut client, &[0x02]).await;
    let started = std::time::Instant::now();
    let status = subnegotiate(&mut client, b"user", b"wrong").await;
    assert_eq!(status, vec![0x01, 0x01]);
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "the refusal waited: {:?}",
        started.elapsed()
    );
}

/// A listener whose first accepts fail with a transient error.
struct Flaky {
    inner: TcpListener,
    failures: Mutex<Vec<io::ErrorKind>>,
}

impl SocksListener for Flaky {
    type Conn = TcpConn;

    async fn accept(&self) -> io::Result<(TcpConn, SocketAddr)> {
        let next = self.failures.lock().expect("lock").pop();
        if let Some(kind) = next {
            return Err(io::Error::new(kind, "transient"));
        }
        let (stream, peer) = self.inner.accept().await?;
        Ok((TcpConn(stream), peer))
    }
}

#[tokio::test]
async fn a_transient_accept_error_does_not_end_the_proxy() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("address");
    let metrics = Arc::new(Mutex::new(TunnelMetrics::new()));
    let proxy = SocksProxy::new(
        SocksAuth::None,
        FailingOpener { error: None },
        SocksLimits::new(4, 4096),
        metrics,
    )
    .with_timeouts(quick(), tokio_sleep());
    let flaky = Flaky {
        inner: listener,
        failures: Mutex::new(vec![
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::ConnectionAborted,
        ]),
    };
    let task = tokio::spawn(proxy.run(flaky));
    let mut client = client(address).await;
    let choice = greet(&mut client, &[0x00]).await;
    assert_eq!(choice, vec![0x05, 0x00]);
    assert!(!task.is_finished(), "the proxy is still serving");
}

#[tokio::test]
async fn a_fatal_accept_error_still_ends_the_proxy() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let metrics = Arc::new(Mutex::new(TunnelMetrics::new()));
    let proxy = SocksProxy::new(
        SocksAuth::None,
        FailingOpener { error: None },
        SocksLimits::new(4, 4096),
        metrics,
    )
    .with_timeouts(quick(), tokio_sleep());
    let flaky = Flaky {
        inner: listener,
        failures: Mutex::new(vec![io::ErrorKind::InvalidInput]),
    };
    let result = tokio::time::timeout(BOUND, proxy.run(flaky)).await;
    assert!(matches!(result, Ok(Err(_))));
}
