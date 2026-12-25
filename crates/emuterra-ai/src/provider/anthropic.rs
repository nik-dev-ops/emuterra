//! The **`anthropic` provider** — the Messages API.
//!
//! ## The wire details, recorded from the provider's own documentation
//!
//! They were read:
//!
//! | what | the value | where it was read |
//! |---|---|---|
//! | the base URL | `https://api.anthropic.com` | <https://platform.claude.com/docs/en/api/messages> |
//! | the request path | `POST /v1/messages` | <https://platform.claude.com/docs/en/api/messages> |
//! | the key's header | `x-api-key: <the key>` | <https://platform.claude.com/docs/en/build-with-claude/streaming> (the `curl` example) |
//! | the version's header | — | <https://platform.claude.com/docs/en/build-with-claude/streaming> (the `curl` example) |
//! | the content's header | `content-type: application/json` | the same |
//! | the body | `{"model", "max_tokens", "messages", "system"?, "temperature"?, "stream"}` | <https://platform.claude.com/docs/en/api/messages> |
//! | a message | `{"role": "user", "content": "<the text>"}` — the `content` may also be an array of blocks | the same |
//! | the answer | `{"model", "content": [{"type": "text", "text": "…"}], "stop_reason", "usage": {"input_tokens", "output_tokens"}}` | the same |
//! | the streaming events | `message_start`, `content_block_start`, `content_block_delta`, `content_block_stop`, `message_delta`, `message_stop`, `ping`, `error` | <https://platform.claude.com/docs/en/build-with-claude/streaming> |
//! | a text delta | `{"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "…"}}` | the same |
//!
//! The events are sent as **server-sent events**: an `event:` line, a `data:`
//! line and a blank line. The other delta types — `thinking_delta`,
//! `signature_delta`, `input_json_delta` — are **not** text and are skipped
//! by this provider (the same page describes them).
//!
//! ## The model ids
//!
//! The two ids offered — the **Opus 5.5** and the **Sonnet 5.5** of the Claude 5 family —
//! were **confirmed against the provider's published model list**:
//! <https://platform.claude.com/docs/en/about-claude/models/overview> carries them in the "Claude
//! API ID" row, and the Messages API's own model list
//! (<https://platform.claude.com/docs/en/api/messages>) carries both.
//!
//! **They are not written here.** The model id lives in the **profile file**, and the code holds
//! none of them — a grep of `src/` for a model id finds nothing, and
//! `the_default_profile_names_claude_opus_5_5` says so.
//!
//! ## The key goes to the provider's own endpoint and nowhere else
//!
//! A profile's endpoint is a URL the program will send a key to, so it is part of the trust
//! decision and not a convenience. The rule:
//!
//! * the endpoint's host is the provider's own (`api.anthropic.com`), **or**
//! * the endpoint is a **loopback** address — this machine, which is where the
//!   fake endpoint of the tests lives and where a local proxy would live;
//!
//! and anything else is **refused before the key is read**. The refusal is not
//! a warning: nothing is sent, and the keychain is not opened.

use std::collections::VecDeque;
use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::{HttpClient, HttpRequest, HttpResponse};
use crate::profile::Profile;
use crate::provider::{Chunk, Completion, CompletionRequest, KeySource, Provider, ProviderError};

/// The provider's own host.
pub const ANTHROPIC_HOST: &str = "api.anthropic.com";

/// The provider's own base URL.
pub const ANTHROPIC_BASE: &str = "https://api.anthropic.com";

/// The path of the Messages API.
pub const MESSAGES_PATH: &str = "/v1/messages";

/// The value of the `anthropic-version` header.
///
/// It is the version the documentation's own `curl` examples carry, read
/// (see the header of this file). The API's versioning page is
/// <https://platform.claude.com/docs/en/api/versioning>.
pub const API_VERSION: &str = "2023-06-01";

/// The ceiling of an answer, in tokens, when the profile names none.
///
/// The API **requires** `max_tokens` — it is not optional in the request — so
/// there has to be a number. It is the provider's own default and not a
/// setting: a profile that names one wins.
pub const DEFAULT_MAX_TOKENS: u32 = 4096;

/// The **anthropic** provider.
pub struct AnthropicProvider {
    profile: Profile,
    client: Arc<dyn HttpClient>,
    key: Arc<dyn KeySource>,
}

impl AnthropicProvider {
    /// A provider for a profile, over a client and a key source.
    pub fn new(
        profile: Profile,
        client: Arc<dyn HttpClient>,
        key: Arc<dyn KeySource>,
    ) -> AnthropicProvider {
        AnthropicProvider {
            profile,
            client,
            key,
        }
    }

    /// **The URL the request goes to.**
    ///
    /// The profile's endpoint, or the provider's own base URL when the profile
    /// names none. The path of the Messages API is appended to it — unless the
    /// endpoint already carries it, because a person who wrote the whole path
    /// into the file meant it.
    pub fn url(&self) -> String {
        messages_url(&self.profile.endpoint)
    }

    /// **Whether the endpoint may carry the key.**
    ///
    /// The provider's own host, or a loopback address. Everything else is
    /// refused — and the refusal happens **before** the key is read.
    pub fn endpoint_allowed(&self) -> bool {
        endpoint_is_allowed(&self.profile.endpoint)
    }

    /// The reason the endpoint is refused, when it is.
    pub fn endpoint_refusal(&self) -> Option<String> {
        if self.endpoint_allowed() {
            return None;
        }
        let host = host_of(&self.profile.endpoint).unwrap_or_default();
        Some(format!(
            "a key is sent to the provider's own host ({ANTHROPIC_HOST}) or to a loopback \
             address, and this endpoint names '{host}'"
        ))
    }

    /// The request, as it goes on the wire.
    ///
    /// `stream` says whether the answer is streamed: the body carries
    /// `"stream": true` and the answer comes back as server-sent events.
    fn build_request(
        &self,
        request: &CompletionRequest,
        stream: bool,
    ) -> Result<HttpRequest, ProviderError> {
        // **The order of the rules is the rule:** the endpoint is checked
        // **before** the key is read. A refused endpoint must not open the
        // keychain — a program that reads a key and then decides not to send
        // it has still put the key in its hands.
        if !self.endpoint_allowed() {
            return Err(ProviderError::EndpointRefused {
                endpoint: self.profile.endpoint.clone(),
                reason: self
                    .endpoint_refusal()
                    .unwrap_or_else(|| "the endpoint is not the provider's own".to_string()),
            });
        }

        let mut headers = vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("anthropic-version".to_string(), API_VERSION.to_string()),
        ];
        if !self.profile.is_local() {
            // The key is read **now**, for this call, and dropped after it.
            let secret = self.key.key().ok_or(ProviderError::NoKey)?;
            headers.push(("x-api-key".to_string(), secret.expose().to_string()));
        }

        let mut body = serde_json::Map::new();
        body.insert("model".to_string(), json!(self.profile.model));
        body.insert(
            "max_tokens".to_string(),
            json!(request
                .max_tokens
                .or(self.profile.max_tokens)
                .unwrap_or(DEFAULT_MAX_TOKENS)),
        );
        // The content is a string with no image and an array of blocks with
        // one: the Messages API's own two shapes.
        let content = if request.images.is_empty() {
            json!(request.prompt)
        } else {
            let mut blocks = vec![crate::vision::text_block(&request.prompt)];
            blocks.extend(request.images.iter().map(|image| image.to_json()));
            json!(blocks)
        };
        body.insert(
            "messages".to_string(),
            json!([{ "role": "user", "content": content }]),
        );
        if let Some(system) = &request.system {
            body.insert("system".to_string(), json!(system));
        }
        if let Some(temperature) = request.temperature.or(self.profile.temperature) {
            body.insert("temperature".to_string(), json!(temperature));
        }
        body.insert("stream".to_string(), json!(stream));

        Ok(HttpRequest {
            url: self.url(),
            headers,
            body: Value::Object(body).to_string().into_bytes(),
        })
    }

    /// Sends the request and hands back the response, with the status checked.
    fn send(
        &self,
        request: &CompletionRequest,
        stream: bool,
    ) -> Result<HttpResponse, ProviderError> {
        let request = self.build_request(request, stream)?;
        let mut response = self
            .client
            .post(&request)
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        // **A redirect is refused**. The client follows none, so the answer
        // arrives with the status of the redirect — and the target it names
        // is **checked against the same rule the first URL is**, so a
        // redirect to a stranger's host is named as one.
        if (300..400).contains(&response.status) {
            return Err(redirect_refusal(
                response.header("location").unwrap_or_default(),
            ));
        }
        if !(200..300).contains(&response.status) {
            let body = response.read_to_string().unwrap_or_default();
            return Err(ProviderError::Status {
                status: response.status,
                body: truncate_body(body),
            });
        }
        Ok(response)
    }
}

/// The ceiling of the body of an error, in bytes.
///
/// It is a limit on **what is taken from another program** — the same kind of
/// constant as `crate::http::MAX_BODY_BYTES` — and the provider's own words
/// are somebody else's text and can be long.
pub const MAX_ERROR_BODY_BYTES: usize = 400;

/// Truncates a body to the ceiling, **on a character boundary**.
///
/// `String::truncate` **panics** when the index is not on a boundary, and the
/// body of an error is the provider's own text: arbitrary text from the
/// network, and a multi-byte character at the ceiling is ordinary. A panic
/// here is a crash on the thread that asked the question.
fn truncate_body(mut body: String) -> String {
    if body.len() <= MAX_ERROR_BODY_BYTES {
        return body;
    }
    let mut end = MAX_ERROR_BODY_BYTES;
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    body.truncate(end);
    body
}

/// The refusal of a **redirect**.
///
/// A redirect is **never** followed: the client does not follow one, and the
/// provider refuses the answer that names one. The reason names the rule and
/// the host the redirect names — and the target is held to the **same** rule
/// the first URL is, so a redirect to a host that may not carry a key is
/// named as such.
fn redirect_refusal(location: &str) -> ProviderError {
    let location = location.trim();
    if location.is_empty() {
        return ProviderError::EndpointRefused {
            endpoint: String::new(),
            reason: "a redirect is not followed, and this one names no place".to_string(),
        };
    }
    let host = host_of(location).unwrap_or_default();
    let mut reason = format!(
        "a redirect is not followed: the answer names '{location}', and a key goes to the \
         provider's own host ({ANTHROPIC_HOST}) or to a loopback address only"
    );
    if !endpoint_is_allowed(location) {
        reason.push_str(&format!(" — and '{host}' is not one of them"));
    }
    ProviderError::EndpointRefused {
        endpoint: location.to_string(),
        reason,
    }
}

impl Provider for AnthropicProvider {
    fn name(&self) -> &str {
        "anthropic"
    }

    fn models(&self) -> Vec<String> {
        // **No model id of the provider's own**: the model is data in the
        // profile file.
        if self.profile.model.trim().is_empty() {
            Vec::new()
        } else {
            vec![self.profile.model.clone()]
        }
    }

    fn complete(&self, request: &CompletionRequest) -> Result<Completion, ProviderError> {
        let mut response = self.send(request, false)?;
        let text = response
            .read_to_string()
            .map_err(|e| ProviderError::Malformed {
                detail: e.to_string(),
            })?;
        let answer: MessageResponse =
            serde_json::from_str(&text).map_err(|e| ProviderError::Malformed {
                detail: format!("the answer is not a message: {e}"),
            })?;
        Ok(answer.into_completion())
    }

    fn stream(
        &self,
        request: &CompletionRequest,
    ) -> Result<Box<dyn Iterator<Item = Result<Chunk, ProviderError>> + Send>, ProviderError> {
        let response = self.send(request, true)?;
        let reader = response.into_reader();
        Ok(Box::new(SseStream::new(reader)))
    }
}

/// The URL of the Messages API for an endpoint.
///
/// The endpoint is the profile's own, or the provider's base URL. The path is
/// appended unless the endpoint already carries it.
pub fn messages_url(endpoint: &str) -> String {
    let base = if endpoint.trim().is_empty() {
        ANTHROPIC_BASE.to_string()
    } else {
        endpoint.trim().trim_end_matches('/').to_string()
    };
    if base.ends_with(MESSAGES_PATH) {
        base
    } else {
        format!("{base}{MESSAGES_PATH}")
    }
}

/// Whether an endpoint may carry the key.
///
/// The provider's own host, or a **loopback** address. The loopback is the
/// machine this program runs on: the fake endpoint of the tests, and a local
/// proxy. It is **not** a way to reach a third party.
pub fn endpoint_is_allowed(endpoint: &str) -> bool {
    let base = if endpoint.trim().is_empty() {
        ANTHROPIC_BASE
    } else {
        endpoint.trim()
    };
    let Some(host) = host_of(base) else {
        return false;
    };
    if host == ANTHROPIC_HOST {
        return true;
    }
    is_loopback(&host)
}

/// Whether a host is a loopback address.
///
/// The rule is the **provider's**, and the `openai` provider asks the same
/// question of the same host — so it is written **once**, here, and the other
/// provider borrows it. Two copies of "is this the loopback" are two answers
/// to one question.
pub(crate) fn is_loopback(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    if let Ok(address) = host.parse::<Ipv4Addr>() {
        return address.is_loopback();
    }
    // The IPv6 loopback, in the two spellings a URL may use.
    host == "::1" || host == "[::1]"
}

/// The host of a URL, in lower case and without the port.
///
/// It is written here and not with a URL crate: the AI crate does not depend on
/// one, and the rule is **three lines of string work** — a scheme, an
/// authority, an optional port.
///
/// The `openai` provider asks the same question of the same URLs, so the
/// function is shared rather than written twice.
pub(crate) fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        // An IPv6 literal: `[::1]:8080`.
        rest.split(']').next()?
    } else {
        authority.split(':').next()?
    };
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

/// The answer of a **non-streamed** call.
///
/// Only the fields this program uses are read, and every one of them has a
/// default: a provider that adds a field does not break the reader, and a
/// provider that leaves one out does not either.
#[derive(Debug, Deserialize)]
struct MessageResponse {
    #[serde(default)]
    content: Vec<ContentBlock>,
    #[serde(default)]
    model: String,
    #[serde(default)]
    stop_reason: Option<String>,
    #[serde(default)]
    usage: Option<Usage>,
}

/// One block of an answer.
#[derive(Debug, Deserialize)]
struct ContentBlock {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    text: String,
}

/// The token counts of an answer.
#[derive(Debug, Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
}

impl MessageResponse {
    /// The answer, as the program uses it.
    fn into_completion(self) -> Completion {
        let text = self
            .content
            .iter()
            .filter(|block| block.kind == "text")
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("");
        Completion {
            text,
            model: self.model,
            stop_reason: self.stop_reason,
            input_tokens: self.usage.as_ref().and_then(|u| u.input_tokens),
            output_tokens: self.usage.as_ref().and_then(|u| u.output_tokens),
            // The Anthropic shape's tool calls are `tool_use` **blocks**, and
            // they are not supported: this provider answers with
            // the text.
            tool_calls: Vec::new(),
        }
    }
}

/// **One server-sent event.**
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// The event's name — `message_start`, `content_block_delta`, …
    pub event: String,
    /// The event's data — the JSON the provider sent.
    pub data: String,
}

/// The **decoder**: bytes in, events out.
///
/// It is a **state machine over a buffer**, because a streamed answer arrives
/// in pieces and an event can be split across two of them. A decoder that
/// read the whole body and then split it would not be a decoder at all — it
/// would be a splitter, and it could not answer "the text so far".
///
/// **The buffer is bytes, and the decoding happens on a whole block.** A decoder that decoded each
/// chunk on its own replaced the half of a multi-byte character at the end of the chunk **before**
/// the rest of the character arrived: the `é` of `café` became two U+FFFD, the JSON stayed valid,
/// and the person read mojibake instead of the answer. The bytes stay in the buffer until a whole
/// event is there, and the block is decoded once.
///
/// The rules it follows are the ones of the [server-sent events
/// format](https://developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events):
/// a block ends at a blank line, a line that starts with `:` is a **comment**
/// and is ignored, and a block may carry several `data:` lines (they are
/// joined with a newline).
pub struct SseDecoder {
    buffer: Vec<u8>,
}

impl SseDecoder {
    /// A decoder with an empty buffer.
    pub fn new() -> SseDecoder {
        SseDecoder { buffer: Vec::new() }
    }

    /// Feeds bytes and hands back the events that are **complete**.
    ///
    /// The bytes that make up an incomplete event stay in the buffer, so the
    /// next call completes them.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        self.take_complete()
    }

    /// The events that are left when the stream ends.
    ///
    /// A stream that ends in the middle of an event is a stream that was cut
    /// short, and the event that was cut is **handed back**: its JSON is cut
    /// with it, so the provider turns it into a **malformed stream** and the
    /// caller sees the text that came before it **and** the error. The answer
    /// is not silently short — an answer that looks whole and is not is worse
    /// than an error.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let rest = std::mem::take(&mut self.buffer);
        let mut events = Vec::new();
        // The tail holds no blank line — a block that was complete was taken
        // already — so it is one block, and it is the event that was cut.
        let text = String::from_utf8_lossy(&rest);
        for block in text.split("\n\n") {
            if let Some(event) = parse_block(block) {
                events.push(event);
            }
        }
        events
    }

    /// Takes the complete blocks out of the buffer.
    fn take_complete(&mut self) -> Vec<SseEvent> {
        normalize_crlf(&mut self.buffer);
        let mut events = Vec::new();
        while let Some(at) = find(&self.buffer, b"\n\n") {
            let block: Vec<u8> = self.buffer.drain(..at).collect();
            self.buffer.drain(..2);
            if let Some(event) = parse_block(&String::from_utf8_lossy(&block)) {
                events.push(event);
            }
        }
        events
    }
}

impl Default for SseDecoder {
    fn default() -> SseDecoder {
        SseDecoder::new()
    }
}

/// Removes the `\r` of every `\r\n`, in place.
///
/// A line ending may be CRLF, and the CRLF may be split across two chunks —
/// so the **whole** buffer is normalized, every time. A `\r` at the very end
/// of the buffer is **kept**: the `\n` that belongs to it may be in the next
/// chunk, and a `\r` that is dropped early would leave the `\n` alone.
fn normalize_crlf(buffer: &mut Vec<u8>) {
    let mut out: Vec<u8> = Vec::with_capacity(buffer.len());
    let mut at = 0;
    while at < buffer.len() {
        let byte = buffer[at];
        if byte == b'\r' && at + 1 < buffer.len() && buffer[at + 1] == b'\n' {
            at += 1;
            continue;
        }
        out.push(byte);
        at += 1;
    }
    *buffer = out;
}

/// The place of a byte pattern in a buffer.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&at| &haystack[at..at + needle.len()] == needle)
}

/// Parses one block of a server-sent event stream.
fn parse_block(block: &str) -> Option<SseEvent> {
    let mut event = String::new();
    let mut data: Vec<String> = Vec::new();
    for line in block.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("event:") {
            event = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data:") {
            // The format allows one optional space after the colon.
            data.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        }
    }
    if event.is_empty() && data.is_empty() {
        return None;
    }
    Some(SseEvent {
        event,
        data: data.join("\n"),
    })
}

/// The **stream**: the events, read out of the body, as the chunks of the
/// answer.
struct SseStream {
    reader: Box<dyn Read + Send>,
    decoder: SseDecoder,
    pending: VecDeque<Result<Chunk, ProviderError>>,
    done: bool,
}

impl SseStream {
    /// A stream over a body.
    fn new(reader: Box<dyn Read + Send>) -> SseStream {
        SseStream {
            reader,
            decoder: SseDecoder::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// Reads the next piece of the answer, or the next error.
    fn next_piece(&mut self) -> Option<Result<Chunk, ProviderError>> {
        if let Some(piece) = self.pending.pop_front() {
            return Some(piece);
        }
        if self.done {
            return None;
        }
        let mut buffer = [0u8; 4096];
        loop {
            match self.reader.read(&mut buffer) {
                Ok(0) => {
                    // The stream ended. The events that were cut in half are
                    // dropped: a half-event is not an answer.
                    self.done = true;
                    for event in self.decoder.finish() {
                        self.push_event(event);
                    }
                    return self.pending.pop_front();
                }
                Ok(n) => {
                    for event in self.decoder.push(&buffer[..n]) {
                        self.push_event(event);
                    }
                    if let Some(piece) = self.pending.pop_front() {
                        return Some(piece);
                    }
                }
                Err(e) => {
                    self.done = true;
                    self.pending
                        .push_back(Err(ProviderError::Transport(e.to_string())));
                    return self.pending.pop_front();
                }
            }
        }
    }

    /// Turns an event into a piece of the answer — or into nothing.
    fn push_event(&mut self, event: SseEvent) {
        match event.event.as_str() {
            "content_block_delta" => match text_of_delta(&event.data) {
                Ok(Some(text)) => self.pending.push_back(Ok(Chunk { text })),
                Ok(None) => {}
                Err(detail) => self
                    .pending
                    .push_back(Err(ProviderError::MalformedStream { detail })),
            },
            "error" => {
                let (kind, message) = error_of(&event.data);
                self.pending
                    .push_back(Err(ProviderError::StreamError { kind, message }));
            }
            // `message_start`, `content_block_start`, `content_block_stop`,
            // `message_delta`, `message_stop` and `ping` carry no text this
            // program shows — the answer is the text deltas. An **unknown**
            // event is ignored too: the provider's own versioning policy says
            // new event types may be added and that a client has to handle them
            // gracefully.
            _ => {}
        }
    }
}

impl Iterator for SseStream {
    type Item = Result<Chunk, ProviderError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_piece()
    }
}

/// The text of a `content_block_delta`.
///
/// `Ok(None)` is a delta that is **not** a text delta — a thinking delta, a
/// signature, a tool's partial JSON — and it is not an error: this program
/// shows the text and nothing else.
fn text_of_delta(data: &str) -> Result<Option<String>, String> {
    let value: Value =
        serde_json::from_str(data).map_err(|e| format!("the delta is not JSON: {e}"))?;
    let Some(delta) = value.get("delta") else {
        return Err("the delta has no 'delta' field".to_string());
    };
    let kind = delta
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind != "text_delta" {
        return Ok(None);
    }
    match delta.get("text").and_then(Value::as_str) {
        Some(text) => Ok(Some(text.to_string())),
        None => Err("the text delta has no 'text' field".to_string()),
    }
}

/// The kind and the message of an `error` event.
fn error_of(data: &str) -> (String, String) {
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return ("error".to_string(), data.to_string());
    };
    let error = value.get("error");
    let kind = error
        .and_then(|e| e.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("error")
        .to_string();
    let message = error
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (kind, message)
}
