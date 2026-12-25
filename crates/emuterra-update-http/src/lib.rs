//! The **transport** — how the updater's bytes travel.
//!
//! ## What this crate is
//!
//! **This crate is the product's half of that seam.** The command line and the
//! window both use it, so that a check run from the shell and a check run from
//! the window read the same bytes and reach the same answer.
//!
//! ## The transport speaks **plain HTTP**, and says so
//!
//! The trust in an update is **the signature**, not the channel: the manifest
//! is verified against the compiled-in minisign key and the artefact is
//! verified against the SHA-256 the signed manifest names. A download that was
//! tampered with is refused whatever it travelled over.
//!
//! So the transport is `std::net::TcpStream` and the standard library, and it
//! carries **no package** into any closure — which matters, because the
//! shipped command line is 14.176 MiB against a bound of 15
//! (`docs/budgets.md`, row `cli_binary_size`) and a TLS stack is about a
//! megabyte of it.
//!
//! An **`https://` URL is refused with a sentence**, never fetched in the
//! clear.
//!
//! ## What the transport does **not** do
//!
//! - it does not **follow a redirect**: a redirect is an answer the updater
//!   refuses, and the transport says so instead of following it to a host
//!   nobody checked;
//! - it does not **send a credential**: the updater's requests carry the
//!   version and the channel and nothing else;
//! - it does not **retry**: the retry rules belong to the updater, above the
//!   seam, and not to the client.
//!
//! ## The limits
//!
//! Two, and both are about what is taken from another program: the **body**
//! is at most [`MAX_BODY_BYTES`], and the **request** is at most
//! [`MAX_URL_BYTES`]. A server that answers with a gigabyte is a server that
//! takes the memory of the machine first, and the ceiling stops it.

use emuterra_update::{FetchError, Transport};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// The ceiling of one answer's body, in bytes.
///
/// The same kind of constant as the AI layer's `MAX_BODY_BYTES` and the
/// window's `MAX_URL_LEN`: a limit on **what is taken from another program**,
/// and not a setting.
pub const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

/// The ceiling of a URL's length, in bytes.
pub const MAX_URL_BYTES: usize = 4096;

/// The **default** timeout of one request, in seconds.
///
/// The updater's own settings carry no timeout today (the schema has none),
/// and a client that can wait for ever is a client that hangs the person who
/// asked for a check — so the ceiling is here, in the transport, and it is
/// named.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// The **default total deadline** of one request: connect, send and the whole
/// body together. The per-read timeout alone lets a server that trickles one
/// byte every few seconds hold a check for hours.
pub const DEFAULT_TOTAL_DEADLINE: Duration = Duration::from_secs(600);

/// The most that is reserved up front from a header's say-so.
const MAX_INITIAL_RESERVE: usize = 64 * 1024;

/// A stream whose every read is bounded by the per-read timeout **and** by one
/// overall deadline.
pub(crate) struct DeadlineStream {
    inner: TcpStream,
    timeout: Duration,
    deadline: Instant,
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the total deadline of the request passed",
            ));
        }
        self.inner
            .set_read_timeout(Some(remaining.min(self.timeout)))?;
        self.inner.read(buf)
    }
}

/// The transport — an HTTP client over `std::net::TcpStream`.
///
/// The client is **blocking**, and it is used from a place that is allowed to
/// block: the command line (which is a process of its own) and the window's
/// worker thread (the window's thread draws; it does not wait for a server).
#[derive(Clone, Debug)]
pub struct HttpTransport {
    timeout: Duration,
    total: Duration,
}

impl HttpTransport {
    /// A transport with the given **timeout**.
    ///
    /// The timeout is the socket's own read and write timeout, so a server
    /// that stops answering ends the request instead of holding it for ever.
    pub fn new(timeout: Duration) -> HttpTransport {
        HttpTransport {
            timeout,
            total: DEFAULT_TOTAL_DEADLINE,
        }
    }

    /// The same transport with another **total deadline** for one request.
    pub fn with_total_deadline(mut self, total: Duration) -> HttpTransport {
        self.total = total;
        self
    }

    /// The total deadline of one request.
    pub fn total_deadline(&self) -> Duration {
        self.total
    }

    /// A transport with the crate's default timeout.
    pub fn with_default_timeout() -> HttpTransport {
        HttpTransport::new(DEFAULT_TIMEOUT)
    }

    /// The timeout of one request.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

impl Transport for HttpTransport {
    /// Fetches the bytes of `url`.
    ///
    /// The two failures are **different facts** and stay different: a server
    /// that answered with a status that is not a success is
    /// [`FetchError::Status`], and a server that could not be reached — or
    /// answered with something that is not HTTP — is
    /// [`FetchError::Transport`].
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        #[cfg(feature = "tls")]
        if url.starts_with("https://") {
            return get_https(url, self.timeout, self.total);
        }
        let target = Target::parse(url)?;
        let deadline = Instant::now() + self.total;
        let mut stream = connect(&target, url, self.timeout.min(self.total))?;
        let request = target.request();
        stream
            .write_all(request.as_bytes())
            .and_then(|_| stream.flush())
            .map_err(|e| transport_error(url, format!("cannot send the request: {e}")))?;

        let stream = stream
            .try_clone()
            .map_err(|e| transport_error(url, format!("cannot use the socket: {e}")))?;
        let mut reader = BufReader::new(DeadlineStream {
            inner: stream,
            timeout: self.timeout,
            deadline,
        });
        let status = read_status(&mut reader, url)?;
        if !(200..300).contains(&status) {
            return Err(FetchError::Status {
                url: url.to_string(),
                status,
            });
        }
        let headers = read_headers(&mut reader, url)?;
        read_body(&mut reader, &headers, url)
    }
}

/// The `https://` path: `ureq` over `rustls`, no redirect, one global deadline,
/// the same body ceiling.
#[cfg(feature = "tls")]
fn get_https(url: &str, timeout: Duration, total: Duration) -> Result<Vec<u8>, FetchError> {
    use std::sync::Once;
    if url.len() > MAX_URL_BYTES {
        return Err(transport_error(
            url,
            format!("the URL is longer than {MAX_URL_BYTES} bytes"),
        ));
    }
    static ONCE: Once = Once::new();
    // The error means a provider is installed already, which is fine.
    ONCE.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(total))
        .timeout_connect(Some(timeout))
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("User-Agent", "emuterra")
        .call()
        .map_err(|e| transport_error(url, e.to_string()))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(FetchError::Status {
            url: url.to_string(),
            status,
        });
    }
    let mut body = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|e| transport_error(url, format!("cannot read the body: {e}")))?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(transport_error(
            url,
            format!("the answer is longer than the ceiling of {MAX_BODY_BYTES} bytes"),
        ));
    }
    Ok(body)
}

/// The transport's own failure — a sentence for the person and the reason for
/// the log.
fn transport_error(url: &str, message: String) -> FetchError {
    FetchError::Transport {
        url: url.to_string(),
        message,
    }
}

/// Where a request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    host: String,
    port: u16,
    /// The path and the query, as the request line carries them.
    path: String,
}

impl Target {
    /// Reads a URL.
    ///
    /// **Only `http://` is accepted.** An `https://` URL is refused with a
    /// sentence that says why, and every other scheme is refused with the
    /// same kind of sentence: this transport does not speak it.
    fn parse(url: &str) -> Result<Target, FetchError> {
        if url.len() > MAX_URL_BYTES {
            return Err(transport_error(
                url,
                format!("the URL is longer than {MAX_URL_BYTES} bytes"),
            ));
        }
        let Some(rest) = url.strip_prefix("http://") else {
            if url.starts_with("https://") {
                return Err(transport_error(
                    url,
                    "this build fetches over plain HTTP; the manifest's signature is \
                     what makes a fetch safe, and TLS comes with the update server"
                        .to_string(),
                ));
            }
            return Err(transport_error(
                url,
                "the URL is not one this transport speaks: it wants http://<host>/<path>"
                    .to_string(),
            ));
        };
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        if authority.is_empty() {
            return Err(transport_error(url, "the URL names no host".to_string()));
        }
        let (host, port) = match authority.rsplit_once(':') {
            // A port that is not a number is not a port: the URL is wrong and
            // the sentence says so.
            Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                let port = port.parse::<u16>().map_err(|_| {
                    transport_error(url, format!("the port `{port}` is not a port"))
                })?;
                (host.to_string(), port)
            }
            _ => (authority.to_string(), 80),
        };
        if host.is_empty() {
            return Err(transport_error(url, "the URL names no host".to_string()));
        }
        Ok(Target {
            host,
            port,
            path: path.to_string(),
        })
    }

    /// The request line and the headers, as the bytes that go on the wire.
    ///
    /// The `Host` header carries the **port** when it is not the default one,
    /// because a server that answers on 8080 and is asked for `example` is
    /// asked for the wrong virtual host.
    fn request(&self) -> String {
        let host = if self.port == 80 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        };
        format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {host}\r\n\
             User-Agent: emuterra\r\n\
             Accept: */*\r\n\
             Connection: close\r\n\
             \r\n",
            path = self.path,
            host = host,
        )
    }
}

/// Opens the connection.
fn connect(target: &Target, url: &str, timeout: Duration) -> Result<TcpStream, FetchError> {
    let address = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| transport_error(url, format!("cannot resolve the host: {e}")))?;
    let mut last: Option<std::io::Error> = None;
    for address in address {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => {
                // A socket that cannot take its timeouts would block for ever:
                // that is a failure of the request, not something to ignore.
                stream
                    .set_read_timeout(Some(timeout))
                    .and_then(|_| stream.set_write_timeout(Some(timeout)))
                    .map_err(|e| transport_error(url, format!("cannot set the timeouts: {e}")))?;
                return Ok(stream);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(transport_error(
        url,
        format!(
            "cannot connect to {}:{}: {}",
            target.host,
            target.port,
            last.map(|e| e.to_string())
                .unwrap_or_else(|| "the host has no address".to_string())
        ),
    ))
}

/// Reads the status line and answers with the status it carries.
fn read_status(reader: &mut BufReader<DeadlineStream>, url: &str) -> Result<u16, FetchError> {
    let mut line = String::new();
    let read = reader
        .read_line(&mut line)
        .map_err(|e| transport_error(url, format!("cannot read the answer: {e}")))?;
    if read == 0 {
        return Err(transport_error(
            url,
            "the server closed the connection without answering".to_string(),
        ));
    }
    let mut parts = line.split_whitespace();
    let version = parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/") {
        return Err(transport_error(
            url,
            "the answer is not HTTP: it does not begin with a status line".to_string(),
        ));
    }
    let status = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| transport_error(url, "the status line carries no status".to_string()))?;
    Ok(status)
}

/// The headers of the answer, as the pairs that matter.
#[derive(Clone, Debug, Default)]
struct Headers {
    content_length: Option<u64>,
    chunked: bool,
}

fn read_headers(reader: &mut BufReader<DeadlineStream>, url: &str) -> Result<Headers, FetchError> {
    let mut headers = Headers::default();
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| transport_error(url, format!("cannot read the headers: {e}")))?;
        if read == 0 {
            return Err(transport_error(
                url,
                "the server closed the connection in the middle of the headers".to_string(),
            ));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            return Ok(headers);
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "content-length" => headers.content_length = value.parse::<u64>().ok(),
            "transfer-encoding" => {
                headers.chunked = value.to_ascii_lowercase().contains("chunked");
            }
            _ => {}
        }
    }
}

/// Reads the body of the answer.
///
/// Three shapes are read, and the fourth is refused with a sentence: a
/// **length** the server named, a **chunked** body, and a body that ends when
/// the connection ends. A body the server described in a way this transport
/// does not know is not guessed at.
fn read_body(
    reader: &mut BufReader<DeadlineStream>,
    headers: &Headers,
    url: &str,
) -> Result<Vec<u8>, FetchError> {
    if headers.chunked {
        return read_chunked(reader, url);
    }
    let mut body = Vec::new();
    match headers.content_length {
        Some(length) => {
            if length > MAX_BODY_BYTES {
                return Err(transport_error(
                    url,
                    format!("the answer is {length} bytes and the ceiling is {MAX_BODY_BYTES}"),
                ));
            }
            body.reserve((length as usize).min(MAX_INITIAL_RESERVE));
            reader
                .take(length)
                .read_to_end(&mut body)
                .map_err(|e| transport_error(url, format!("cannot read the body: {e}")))?;
            if body.len() as u64 != length {
                return Err(transport_error(
                    url,
                    format!(
                        "the answer is shorter than the {length} bytes it announced \
                         ({} bytes arrived)",
                        body.len()
                    ),
                ));
            }
        }
        None => {
            reader
                .take(MAX_BODY_BYTES)
                .read_to_end(&mut body)
                .map_err(|e| transport_error(url, format!("cannot read the body: {e}")))?;
            if body.len() as u64 >= MAX_BODY_BYTES {
                return Err(transport_error(
                    url,
                    format!("the answer is longer than the ceiling of {MAX_BODY_BYTES} bytes"),
                ));
            }
        }
    }
    Ok(body)
}

/// Reads a **chunked** body.
fn read_chunked(reader: &mut BufReader<DeadlineStream>, url: &str) -> Result<Vec<u8>, FetchError> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| transport_error(url, format!("cannot read the body: {e}")))?;
        if read == 0 {
            return Err(transport_error(
                url,
                "the server closed the connection in the middle of the body".to_string(),
            ));
        }
        let line = line.trim();
        // A chunk's size may carry extensions; the size is the first word.
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = u64::from_str_radix(size_text, 16)
            .map_err(|_| transport_error(url, format!("`{size_text}` is not a chunk's size")))?;
        if size == 0 {
            return Ok(body);
        }
        if body.len() as u64 + size > MAX_BODY_BYTES {
            return Err(transport_error(
                url,
                format!("the answer is longer than the ceiling of {MAX_BODY_BYTES} bytes"),
            ));
        }
        // Grown as the bytes arrive, never reserved from the size line alone.
        let before = body.len();
        reader
            .by_ref()
            .take(size)
            .read_to_end(&mut body)
            .map_err(|e| transport_error(url, format!("cannot read the body: {e}")))?;
        if (body.len() - before) as u64 != size {
            return Err(transport_error(
                url,
                "the server closed the connection in the middle of a chunk".to_string(),
            ));
        }
        // The CRLF that ends the chunk.
        let mut end = String::new();
        let _ = reader.read_line(&mut end);
    }
}
