//! The **HTTP seam** — the one place this program speaks to the network.
//!
//! The seam is a **trait** ([`HttpClient`]), and that is the whole design: a
//! test answers without a socket, and the provider's own tests run against a
//! **fake endpoint** on the loopback. Nothing in this crate opens a socket to
//! anything but the endpoint a caller hands over.
//!
//! ## Why `ureq`, and why it is behind this seam
//!
//! The client is `ureq` 3 over `rustls` 0.23 with the `aws-lc-rs` provider and
//! the **platform's** trust store — the reasoning and the measurements are in
//! the crate's own `Cargo.toml`. It is **blocking**, which is the right shape
//! here: an AI call runs on a worker thread, never on the thread that draws the
//! window, and the CLI needs no runtime for it.
//!
//! ## What the seam does *not* do
//!
//! It does not decide what a status code means, and it does not parse a
//! provider's answer. A **status is data**: the client is configured **not** to
//! turn a 4xx or a 5xx into an error, because the provider's own rules (the
//! retry of a 429, the refusal of a 401) are the provider's business. A client that turned a 429 into a
//! transport error would take the answer away from the code that is allowed to
//! act on it.
//!
//! ## The two verbs
//!
//! `post` is the completion; `get` is the **listing of a server's models**
//! (`GET /v1/models`), which is how a person finds out what a local server
//! can answer with. The `get` has a **default that refuses**, so a client
//! that cannot speak it says so instead of handing back an empty list that
//! looks like a server with no models.

use std::fmt;
use std::io::Read;
use std::sync::Once;
use std::time::Duration;

/// A request the program makes.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// The URL, in full.
    pub url: String,
    /// The headers, in the order they were added.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl HttpRequest {
    /// A request with no headers and no body.
    pub fn new(url: impl Into<String>) -> HttpRequest {
        HttpRequest {
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Adds a header.
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> HttpRequest {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Sets the body.
    pub fn with_body(mut self, body: impl Into<Vec<u8>>) -> HttpRequest {
        self.body = body.into();
        self
    }

    /// The value of a header, **case-insensitively** — HTTP header names are
    /// case-insensitive and a test that compares them exactly is a test that
    /// breaks on the provider's own capitalisation.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A response: the status, the headers and a body that has **not** been read.
///
/// The body is a **reader** and not a `Vec<u8>`, because a streamed answer
/// arrives in pieces and a seam that handed the whole body over at once could
/// not stream at all.
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The headers.
    pub headers: Vec<(String, String)>,
    body: Box<dyn Read + Send>,
}

impl HttpResponse {
    /// A response whose body is read from `body`.
    pub fn new(
        status: u16,
        headers: Vec<(String, String)>,
        body: impl Read + Send + 'static,
    ) -> HttpResponse {
        HttpResponse {
            status,
            headers,
            body: Box::new(body),
        }
    }

    /// A response whose body is already in hand.
    pub fn from_bytes(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> HttpResponse {
        HttpResponse::new(status, headers, std::io::Cursor::new(body))
    }

    /// The value of a header, **case-insensitively**.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The body, read to the end, as text.
    pub fn read_to_string(&mut self) -> Result<String, HttpError> {
        let mut text = String::new();
        self.body
            .read_to_string(&mut text)
            .map_err(|e| HttpError::Body(e.to_string()))?;
        Ok(text)
    }

    /// The body, read to the end, as bytes.
    pub fn read_to_vec(&mut self) -> Result<Vec<u8>, HttpError> {
        let mut bytes = Vec::new();
        self.body
            .read_to_end(&mut bytes)
            .map_err(|e| HttpError::Body(e.to_string()))?;
        Ok(bytes)
    }

    /// The body, taken out — for a reader that is read in pieces.
    pub fn into_reader(self) -> Box<dyn Read + Send> {
        self.body
    }
}

/// The `Debug` of a request prints the URL, the **names** of the headers and
/// the **length** of the body, and never a header's value and never the body.
///
/// It is the **same rule the response has** (`HttpResponse`'s own `Debug`),
/// and it is the rule the request needs more: the Anthropic key is in the
/// provider's `x-api-key` header and the prompt is in the body, and other
/// parts of the program (the redaction, the audit, `emt ai test`) **print**
/// requests — a derived `Debug` would put the key into every log file and
/// every test failure.
impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(n, _)| n.as_str()).collect();
        f.debug_struct("HttpRequest")
            .field("url", &self.url)
            .field("headers", &names)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

/// The `Debug` of a response prints the status and the **names** of the
/// headers, and never the body: an answer can carry the session's text, and a
/// `Debug` is what ends up in a test failure.
impl fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(n, _)| n.as_str()).collect();
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("headers", &names)
            .finish()
    }
}

/// What can go wrong on the way to the network and back.
///
/// The variants are **facts** and not sentences: a caller decides what to do
/// with each one. A **status is not here** — it is data on the response, and
/// the provider's own rules own it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// The transport failed: no socket, a refused connection, a timeout, a
    /// URL the client cannot use.
    Transport(String),
    /// The response arrived but its body could not be read.
    Body(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(detail) => write!(f, "the request failed: {detail}"),
            Self::Body(detail) => write!(f, "the answer could not be read: {detail}"),
        }
    }
}

impl std::error::Error for HttpError {}

/// **The seam.** One method, because one method is what a provider needs.
///
/// A test answers with a canned response and records what it was sent; the
/// product answers over the network.
pub trait HttpClient: Send + Sync {
    /// Sends the request and hands back the answer.
    ///
    /// A **4xx or a 5xx is a response, not an error**: the status is on the
    /// response and the provider decides what it means.
    fn post(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError>;

    /// Sends a **GET** and hands back the answer.
    ///
    /// It exists for the one request that is not a completion: the **listing
    /// of a server's models** (`GET /v1/models`), which is how a person finds
    /// out what a local server can answer with.
    ///
    /// The **default refuses**, and it is the honest answer: a client that
    /// cannot send a GET is a client that cannot list the models, and an
    /// empty list would look like a server that has none. A client that
    /// speaks it (the product's) overrides it.
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<HttpResponse, HttpError> {
        Err(HttpError::Transport(
            "this client cannot send a GET request".to_string(),
        ))
    }
}

/// The **real** client — `ureq` over `rustls`.
///
/// The client is **blocking**, and it is meant to be used from a worker thread
/// (the window's thread draws; it does not wait for a model).
pub struct UreqClient {
    agent: ureq::Agent,
}

impl UreqClient {
    /// A client with the given **global timeout**.
    ///
    /// `timeout_ms` is the timeout of one call, in milliseconds, and it is
    /// **required**: a client that can be built with no timeout is a client
    /// that hangs the worker for ever, and the AI call runs on a worker — the
    /// window's thread draws; it does not wait for a model.
    ///
    /// The number is the schema's `ai.request_timeout_ms`, read by
    /// [`crate::config::AiSettings::request_timeout`] — the seam holds no copy
    /// of a default.
    pub fn new(timeout_ms: u64) -> UreqClient {
        install_crypto_provider();
        let mut builder = ureq::Agent::config_builder();
        // **A status is data.** The default of `ureq` is to turn a 4xx and a
        // 5xx into an error, and that would take the answer away from the code
        // that is allowed to act on it (the retry of a 429, the refusal of a
        // 401).
        builder = builder.http_status_as_error(false);
        // **No redirect is ever followed**. `ureq` strips exactly two headers
        // on a redirect — `Authorization` and `Cookie` — and the Anthropic key
        // is in the provider's own `x-api-key` header, so a followed redirect
        // carries the credential to a host nobody checked. A redirect that is
        // **refused** with a sentence is better than a request that carries the
        // key.
        builder = builder.max_redirects(0);
        let timeout = Duration::from_millis(timeout_ms);
        builder = builder
            .timeout_global(Some(timeout))
            .timeout_connect(Some(timeout));
        UreqClient {
            agent: builder.build().new_agent(),
        }
    }
}

impl HttpClient for UreqClient {
    fn post(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let mut builder = self.agent.post(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let response = builder
            .send(&request.body[..])
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        Ok(response_of(response))
    }

    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<HttpResponse, HttpError> {
        let mut builder = self.agent.get(url);
        for (name, value) in headers {
            builder = builder.header(name, value);
        }
        let response = builder
            .call()
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        Ok(response_of(response))
    }
}

/// Turns the client's own response into the seam's.
///
/// It is **one** function for the two verbs: the status, the headers and the
/// body reader are the same in both cases, and two copies of that arithmetic
/// are two answers to "what came back".
fn response_of(response: ureq::http::Response<ureq::Body>) -> HttpResponse {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    // The body becomes an **owned** reader (`'static`), so the response can
    // outlive the `ureq` response it came from and can be read in pieces by
    // the provider's own iterator — a streamed answer is not one buffer.
    let reader = response
        .into_body()
        .into_with_config()
        .limit(MAX_BODY_BYTES)
        .reader();
    HttpResponse::new(status, headers, reader)
}

/// The ceiling of one answer's body, in bytes.
///
/// It is a limit on **what is taken from another program** — the same kind of
/// constant as `emuterra_ui::urls::MAX_URL_LEN` — and not a setting: a
/// program that answers with a gigabyte of text is a program the assistant
/// cannot use, and the ceiling stops it from taking the memory of the machine
/// first.
pub const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

/// Installs the `aws-lc-rs` crypto provider as the **process-wide default**.
///
/// It is installed because `ureq` is built with `rustls-no-provider`: it has a
/// rustls and **no provider of its own**, and its own words for that case are
/// a panic ("No CryptoProvider for Rustls … set process default using
/// CryptoProvider::set_default()"). A panic is not an answer, so the provider
/// is installed here — once, before the first request.
///
/// The provider is the tree's own: `aws-lc-rs`, the same one `russh` builds. A
/// second crypto library (`ring`) stays out of the lock.
fn install_crypto_provider() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // The error means "a provider is already installed", which is not a
        // fault: the first installation wins and the program uses it.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}
