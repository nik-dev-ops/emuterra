//! The MCP server **over the network** — the Streamable HTTP transport.
//!
//! # What this module is
//!
//! The **transport** half of the MCP server: the same [`McpServer`], the same
//! thirteen tools, the same three resources and the same permission gate —
//! carried over HTTP.
//!
//! 1. **Loopback only by default.** The address comes from the settings, and
//!    a **non-loopback** address needs the explicit opt-in
//!    (`ai.mcp.allow_remote`). **Every** bind — the loopback too — needs the
//!    bearer token: a web page in a browser reaches `127.0.0.1` as easily as
//!    any other address, so "it is only the loopback" is not a door.
//! 2. **The token is generated per install** and kept in the credential store
//!    (the vault, or the OS keyring), never in the settings file: a settings
//!    file is printed by `config list` and read by everybody who can read the
//!    file.
//! 3. **Every tool keeps the same gate.** The gate is
//!    [`crate::permission::decide`], called by the server itself — this module
//!    only carries the frames to it, and it never decides anything.
//! 4. **The browser is refused.** The MCP transport's security notes name
//!    DNS rebinding and cross-site requests as the attack on a local HTTP
//!    server, and the answer is the one they name: a request with an
//!    `Origin` header is refused (`403`) — this server has no browser
//!    clients, so an `Origin` is a page speaking, not a client — and the
//!    `Host` header must name the bound address, so a rebinding page's own
//!    name is refused the same way.
//!
//! # The transport itself
//!
//! The MCP specification's **Streamable HTTP** transport is: the client **POSTs** a JSON-RPC
//! message and the server answers it. The specification lets the answer be one JSON document
//! (`application/json`) or an event stream (`text/event-stream`); this build answers with the
//! **JSON document**, because the server has no messages of its own to stream.
//!
//! The specification's pages, read:
//!
//! * The lifecycle page of that revision.
//!
//! # What is **not** here
//!
//! * **A session.** The specification lets the server hand out an
//!   `Mcp-Session-Id`; this build does not, so every request is
//!   self-contained.
//! * **A server-to-client stream.** `GET` is answered with `405` and an
//!   `Allow: POST` header, which the specification allows for a server that
//!   has no messages of its own.
//! * **TLS.** The listener speaks plain HTTP on the loopback, and a
//!   non-loopback bind is the person's own decision behind a token — the
//!   transport in front of it (a reverse proxy, a tunnel) is theirs to
//!   arrange.

use std::io::{self, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use emuterra_session::settings::Settings;

use super::protocol::{read_line_bounded, BoundedLine};
use super::McpServer;
use crate::secret::AiStore;

/// The transport the settings name for a listener.
pub const TRANSPORT_LISTEN: &str = "listen";

/// The **profile** half of the token's key, in the AI's own namespace.
const TOKEN_PROFILE: &str = "mcp";

/// The **field** half of the token's key, in the AI's own namespace.
const TOKEN_FIELD: &str = "token";

/// The largest request body the listener reads, in bytes — shared with the
/// stdio transport's frame bound (one constant, in `protocol`).
pub use super::protocol::MAX_BODY_BYTES;

/// The longest request line and header block the listener reads, in bytes.
///
/// A protocol limit, like [`MAX_BODY_BYTES`]: a request that says more than
/// this is not an HTTP request this build speaks.
pub const MAX_HEAD_BYTES: usize = 64 * 1024;

/// How long a connection may say nothing, in seconds.
///
/// A protocol limit: a connection that opens and then goes quiet is not a
/// client, and the listener must not wait for it for ever.
pub const IDLE_TIMEOUT_SECONDS: u64 = 30;

/// How long the **whole request** may take to arrive, in seconds.
///
/// A protocol limit, and the slow-loris bound: the per-read timeout alone
/// lets a client that dribbles one byte every twenty-nine seconds hold a
/// worker for ever. The head and the body together must arrive inside this
/// window, or the connection is refused with `408`.
pub const REQUEST_DEADLINE_SECONDS: u64 = 30;

/// How many connections the server answers **at the same time**.
///
/// A protocol limit: one slow or confirming client must not hold the rest,
/// and a flood of quiet connections must not grow the server without bound.
/// A connection over the limit is refused with `503`.
pub const MAX_CONCURRENT_CONNECTIONS: usize = 16;

/// The paths the server answers on.
const PATH_ROOT: &str = "/";
const PATH_MCP: &str = "/mcp";

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

/// What the settings say about the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The host to bind.
    pub host: String,
    /// The port to bind.
    pub port: u16,
    /// Whether the address is **not** a loopback address.
    pub remote: bool,
    /// Whether a bearer token is **required** — and it is, for **every**
    /// bind: the loopback is reachable by a web page too, so it is not an
    /// open door.
    pub token_required: bool,
}

/// The plan the settings describe, and the reasons there is none.
///
/// `Ok(None)` is **off**: the transport is not `listen`, or the address is
/// empty. An empty address is off rather than a fault: the settings say
/// where the server may listen, and an empty answer says nowhere.
pub fn plan(settings: &Settings) -> Result<Option<Plan>, String> {
    if settings.str_or_default("ai.mcp.transport").trim() != TRANSPORT_LISTEN {
        return Ok(None);
    }
    let address = settings.str_or_default("ai.mcp.listen").trim();
    if address.is_empty() {
        // **An empty address is off** — the same state the product is in
        // today, where the MCP server speaks over stdio and opens no port.
        return Ok(None);
    }
    let (host, port) = split_address(address)?;
    let remote = !is_loopback_host(&host);
    if remote && !settings.bool_or_default("ai.mcp.allow_remote") {
        return Err(format!(
            "the address `{address}` is not a loopback address, so the MCP server may not \
             bind it — `ai.mcp.allow_remote = true` is the explicit opt-in, and the bind \
             also needs a bearer token"
        ));
    }
    if remote && !settings.bool_or_default("ai.mcp.allow_remote_cleartext") {
        return Err(format!(
            "the address `{address}` is not a loopback address and the listener speaks plain              HTTP: the bearer token and every answer would cross the network readable.              Prefer an SSH tunnel to the loopback; `ai.mcp.allow_remote_cleartext = true`              acknowledges the risk"
        ));
    }
    Ok(Some(Plan {
        host,
        port,
        remote,
        token_required: true,
    }))
}

/// Splits `host:port` into its two halves.
fn split_address(address: &str) -> Result<(String, u16), String> {
    let (host, port) = address.rsplit_once(':').ok_or_else(|| {
        format!(
            "the address `{address}` is not one this build understands — it must be \
             `host:port`"
        )
    })?;
    let host = host.trim_matches(|c: char| c == '[' || c == ']');
    if host.is_empty() {
        return Err(format!(
            "the address `{address}` is not one this build understands — the host is empty"
        ));
    }
    let port = port.trim().parse::<u16>().map_err(|_| {
        format!(
            "the address `{address}` is not one this build understands — the port must be \
             a number"
        )
    })?;
    Ok((host.to_string(), port))
}

/// Whether the host half of an address is a **loopback** address.
///
/// The host is one of `127.0.0.0/8`, `::1` or the name `localhost` — the
/// three ways a person writes "this machine" — and anything else is a
/// **remote** address, which needs the opt-in and the token.
pub fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------
// The token
// ---------------------------------------------------------------------------

/// The key the bearer token lives under, in the AI's own namespace.
///
/// The reference is `emuterra.ai.mcp.token` — the shape the key reference
/// module already names — and it is a **secret**, so it never appears in a
/// settings file, in a log line or in an error message.
pub fn token_key() -> emuterra_secrets::SecretKey {
    AiStore::key(TOKEN_PROFILE, TOKEN_FIELD)
}

/// The token the store holds, if it holds one.
///
/// The value is a **secret**: it is read to compare it with the header a
/// client sent, and it is never printed.
pub fn stored_token(store: &dyn emuterra_secrets::SecretStore) -> Result<Option<String>, String> {
    let key = token_key();
    match store.get(&key) {
        Ok(Some(secret)) => Ok(Some(secret.expose().to_string())),
        Ok(None) => Ok(None),
        Err(error) => Err(format!("the bearer token could not be read: {error}")),
    }
}

/// The token the server uses — the stored one, or a **new** one that is stored
/// and returned.
///
/// The token is **generated per install**: the first time a listener needs
/// one, it is made here and kept in the credential store, so the next start
/// finds the same token and the clients that were told it still work.
pub fn ensure_token(store: &dyn emuterra_secrets::SecretStore) -> Result<String, String> {
    if let Some(token) = stored_token(store)? {
        if !token.is_empty() {
            return Ok(token);
        }
    }
    let token = generate_token()?;
    let key = token_key();
    store
        .set(&key, &emuterra_secrets::Secret::new(token.clone()))
        .map_err(|error| format!("the bearer token could not be stored: {error}"))?;
    Ok(token)
}

/// A **fresh** bearer token — thirty-two bytes of the operating system's
/// randomness, in hexadecimal.
fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("the bearer token could not be generated: {error}"))?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

/// Whether the `Authorization` header carries the expected token.
///
/// A **constant-time** comparison: the token is a secret and the length of
/// the time a comparison takes is a fact about it.
fn token_matches(expected: &str, header: Option<&str>) -> bool {
    let Some(header) = header else {
        return false;
    };
    let Some(presented) = header.strip_prefix("Bearer ") else {
        return false;
    };
    let presented = presented.trim();
    if presented.len() != expected.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in expected.bytes().zip(presented.bytes()) {
        difference |= a ^ b;
    }
    difference == 0
}

// ---------------------------------------------------------------------------
// The listener
// ---------------------------------------------------------------------------

/// The MCP server, listening.
#[derive(Debug)]
pub struct Listener {
    listener: TcpListener,
    /// The token the server knows, when it knows one.
    expected: Option<String>,
    /// Whether a request **must** carry that token.
    token_required: bool,
    /// The host half of the bound address — what a request's `Host` header
    /// has to name (the loopback's own names, or the remote bind's own).
    bound_host: String,
    /// The port the listener **actually** bound — the system's own when the
    /// plan asked for the ephemeral port.
    bound_port: u16,
    /// Whether the bind is **not** a loopback address.
    remote: bool,
}

impl Listener {
    /// Binds the configured address.
    ///
    /// The token is **required**: every bind needs one, the loopback too —
    /// a bind without a token is refused before the port is opened.
    pub fn bind(plan: &Plan, token: Option<String>) -> Result<Self, String> {
        if plan.token_required && token.as_deref().unwrap_or_default().is_empty() {
            return Err(
                "the MCP server needs a bearer token, and there is none in the \
                 credential store"
                    .to_string(),
            );
        }
        let address = format!("{}:{}", plan.host, plan.port);
        let listener = TcpListener::bind(&address)
            .map_err(|error| format!("the MCP server could not bind `{address}`: {error}"))?;
        let bound_port = listener
            .local_addr()
            .map(|address| address.port())
            .unwrap_or(plan.port);
        Ok(Listener {
            listener,
            expected: token,
            token_required: plan.token_required,
            bound_host: plan.host.clone(),
            bound_port,
            remote: plan.remote,
        })
    }

    /// The address the listener actually bound — the port is the system's
    /// own when the settings asked for the ephemeral port.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// **Serves** the frames until the listener is dropped.
    ///
    /// **Several connections at once**, each on a thread of its own inside
    /// one scope, and at most [`MAX_CONCURRENT_CONNECTIONS`] of them: a slow
    /// client, a quiet client or a tool call waiting for the person's
    /// confirmation holds **its own** thread and nobody else's. A connection
    /// over the limit is refused with `503` at once. The scope joins every
    /// worker when the listener ends, so no thread outlives the server it
    /// borrows.
    pub fn serve(self, server: &McpServer<'_>) -> io::Result<()> {
        let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for stream in self.listener.incoming() {
                let Ok(stream) = stream else { continue };
                if active.load(std::sync::atomic::Ordering::Acquire) >= MAX_CONCURRENT_CONNECTIONS {
                    // The server is full: say so, and close. The accept loop
                    // is one thread, so the count it reads is its own.
                    let mut stream = stream;
                    let _ = write_error(
                        &mut stream,
                        503,
                        "the MCP server is serving too many connections",
                    );
                    continue;
                }
                active.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                let active = std::sync::Arc::clone(&active);
                let listener = &self;
                scope.spawn(move || {
                    let _ = answer_connection(stream, server, listener);
                    active.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                });
            }
        });
        Ok(())
    }
}

/// Answers **one** connection.
fn answer_connection(
    stream: TcpStream,
    server: &McpServer<'_>,
    listener: &Listener,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECONDS)))?;
    stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECONDS)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;

    // The **whole request** has a deadline, not only each read: a client
    // that dribbles bytes must not hold a worker for ever.
    let deadline = std::time::Instant::now() + Duration::from_secs(REQUEST_DEADLINE_SECONDS);
    let request = match read_request(&mut reader, deadline) {
        Ok(request) => request,
        Err((status, message)) => return write_error(&mut writer, status, &message),
    };

    // The request has **arrived**; what follows is not the request's arrival.
    // `read_request` bounds every read by the request window and leaves that
    // window's last read timeout on the socket — so a connection that now waits
    // for the person's confirmation would carry the arrival deadline into the
    // wait, and a slow confirmation could be cut by a timeout that was only ever
    // meant to bound the request arriving. Clear it: the confirmation takes as
    // long as the person needs, and only the answer's write stays bounded (the
    // write timeout above).
    writer.set_read_timeout(None)?;

    // **The browser is refused first.** An `Origin` header is a page
    // speaking — this server has no browser clients — and a `Host` that is
    // not the bound address is the DNS-rebinding half of the same attack.
    // Both are refused before the token is looked at, so a page learns
    // nothing about the server (the MCP transport's security notes).
    if request.header("origin").is_some() {
        return write_error(
            &mut writer,
            403,
            "this MCP server does not accept browser requests",
        );
    }
    if !host_matches(
        request.header("host"),
        &listener.bound_host,
        listener.bound_port,
        listener.remote,
    ) {
        return write_error(
            &mut writer,
            403,
            "the request's Host is not this server's address",
        );
    }

    // **The token next.** A request without the right token is answered
    // before the body is looked at, so a client that has no token learns
    // nothing about the server.
    match listener.expected.as_deref() {
        // The server knows a token: a request that carries one must carry
        // **that** token, and a request that carries none is refused when
        // the token is required.
        Some(expected) => {
            let presented = request.header("authorization");
            if (listener.token_required || presented.is_some())
                && !token_matches(expected, presented)
            {
                return write_unauthorized(&mut writer);
            }
        }
        // The server knows no token: only a **required** token can be
        // missing here, and the bind refuses to open without one.
        None => {
            if listener.token_required {
                return write_unauthorized(&mut writer);
            }
        }
    }

    if request.method != "POST" {
        return write_error(
            &mut writer,
            405,
            "this MCP server answers POST requests only",
        );
    }
    if !matches!(request.path.as_str(), PATH_ROOT | PATH_MCP) {
        return write_error(&mut writer, 404, "there is no MCP server at this path");
    }
    if request.body.is_empty() {
        return write_error(&mut writer, 400, "the request carries no JSON-RPC message");
    }

    match server.handle(&request.body) {
        // A **notification** is never answered: the JSON-RPC rule is that a
        // notification has no answer at all.
        None => write_empty(&mut writer, 202),
        Some(answer) => write_json(&mut writer, &answer),
    }
}

/// Whether the request's `Host` header names **this** server.
///
/// The DNS-rebinding check the MCP transport's security notes name: a
/// malicious page's name may resolve to the loopback, but the `Host` header
/// still carries the page's own name — so the header has to name the bound
/// address. On a loopback bind any of the loopback's own names is accepted
/// (`localhost`, `127.0.0.0/8`, `::1`); on a remote bind only the bound
/// host itself. The port, when the header carries one, must be the port the
/// listener actually bound. A request without a `Host` is refused: HTTP/1.1
/// requires it, and a client that omits it is not one this build speaks.
fn host_matches(header: Option<&str>, bound_host: &str, bound_port: u16, remote: bool) -> bool {
    let Some(header) = header else {
        return false;
    };
    let header = header.trim();
    // An IPv6 literal is bracketed when it carries a port (`[::1]:7737`).
    let (host, port) = if let Some(rest) = header.strip_prefix('[') {
        match rest.split_once(']') {
            Some((host, tail)) => (host, tail.strip_prefix(':')),
            None => return false,
        }
    } else {
        match header.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (header, None),
        }
    };
    if let Some(port) = port {
        if port.parse::<u16>() != Ok(bound_port) {
            return false;
        }
    }
    if remote {
        host.eq_ignore_ascii_case(bound_host)
    } else {
        is_loopback_host(host)
    }
}

/// One HTTP request, as far as the listener needs it.
struct Request {
    method: String,
    path: String,
    header: Vec<(String, String)>,
    body: String,
}

impl Request {
    /// The value of a header, matched **case-insensitively** — the header
    /// names are case-insensitively in HTTP.
    fn header(&self, name: &str) -> Option<&str> {
        self.header
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Reads one request off the connection, inside the **deadline**.
///
/// Every read waits at most the time that is left of the whole request's
/// window (and never longer than the idle timeout): a slow-loris that says
/// one byte at a time runs out of window, not out of the server's patience.
fn read_request(
    reader: &mut BufReader<TcpStream>,
    deadline: std::time::Instant,
) -> Result<Request, (u16, String)> {
    let mut head = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err((408, "the request did not arrive in time".to_string()));
        }
        let bound = left.min(Duration::from_secs(IDLE_TIMEOUT_SECONDS));
        reader
            .get_ref()
            .set_read_timeout(Some(bound))
            .map_err(|error| (400, format!("the request could not be read: {error}")))?;
        // A header line is read with a bound **before** it is held (SEC-B-7):
        // the room left in the head is the most this line may take, and the
        // helper never keeps more than one byte past it.
        let room = MAX_HEAD_BYTES.saturating_sub(head.len());
        // The listener closes the connection on an error response, so an
        // over-long header line is refused at once and not drained.
        let line = match read_line_bounded(reader, room, false) {
            Ok(BoundedLine::Line(line)) => line,
            Ok(BoundedLine::Eof) => {
                return Err((
                    400,
                    "the connection closed before the request was complete".to_string(),
                ))
            }
            Ok(BoundedLine::TooLong { .. }) => {
                return Err((
                    431,
                    "the request header is larger than this server reads".to_string(),
                ))
            }
            Err(error) => return Err((400, format!("the request could not be read: {error}"))),
        };
        if head.len() + line.len() > MAX_HEAD_BYTES {
            return Err((
                431,
                "the request header is larger than this server reads".to_string(),
            ));
        }
        let blank = line.trim_end_matches(['\r', '\n']).is_empty();
        head.extend_from_slice(line.as_bytes());
        if blank {
            break;
        }
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    if method.is_empty() || path.is_empty() {
        return Err((
            400,
            "the request line is not one this server reads".to_string(),
        ));
    }
    let mut header = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            header.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let length = header
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim().parse::<usize>())
        .transpose()
        .map_err(|_| {
            (
                400,
                "the request's Content-Length is not a number".to_string(),
            )
        })?
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err((
            413,
            "the request body is larger than this server reads".to_string(),
        ));
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err((408, "the request did not arrive in time".to_string()));
        }
        reader
            .get_ref()
            .set_read_timeout(Some(left.min(Duration::from_secs(IDLE_TIMEOUT_SECONDS))))
            .map_err(|error| (400, format!("the request body could not be read: {error}")))?;
        reader
            .read_exact(&mut body)
            .map_err(|error| (400, format!("the request body could not be read: {error}")))?;
    }
    let body = String::from_utf8_lossy(&body).to_string();
    Ok(Request {
        method,
        path,
        header,
        body,
    })
}

/// Writes a JSON answer.
fn write_json(writer: &mut TcpStream, body: &str) -> io::Result<()> {
    write_response(writer, 200, "application/json", body)
}

/// Writes an **empty** answer — the answer to a notification.
fn write_empty(writer: &mut TcpStream, status: u16) -> io::Result<()> {
    write_response(writer, status, "application/json", "")
}

/// Writes a JSON **error** — the transport's own answer, in the shape the
/// JSON-RPC rule uses for a request that never became a message.
fn write_error(writer: &mut TcpStream, status: u16, message: &str) -> io::Result<()> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": serde_json::Value::Null,
        "error": { "code": -32600, "message": message },
    });
    write_response(writer, status, "application/json", &body.to_string())
}

/// Writes the **refusal** of a client that has no token.
fn write_unauthorized(writer: &mut TcpStream) -> io::Result<()> {
    write_response(
        writer,
        401,
        "application/json",
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32001,\"message\":\
         \"this MCP server needs a bearer token\"}}",
    )
}

/// Writes one HTTP response.
fn write_response(
    writer: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &str,
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Connection: close\r\n",
        body.len()
    );
    if status == 405 {
        head.push_str("Allow: POST\r\n");
    }
    if status == 401 {
        head.push_str("WWW-Authenticate: Bearer\r\n");
    }
    head.push_str("\r\n");
    writer.write_all(head.as_bytes())?;
    writer.write_all(body.as_bytes())?;
    writer.flush()?;
    // **A graceful close, not an abortive one.** On Windows a socket closed
    // with unread request bytes still in its receive buffer is closed with a
    // RST, and the client reads that reset instead of the answer. Send the
    // answer, shut the write half (the FIN), and drain what the client sent so
    // nothing is left unread when the socket closes. The client reads the answer
    // and closes its own side (`Connection: close`), so the drain ends at EOF;
    // the bound keeps a client that never closes from holding the worker.
    let _ = writer.shutdown(std::net::Shutdown::Write);
    let _ = writer.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECONDS)));
    let mut drain = Vec::new();
    let _ = writer.read_to_end(&mut drain);
    Ok(())
}
