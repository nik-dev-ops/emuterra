//! The **`anthropic` provider**, against the fake endpoint.
//!
//! Every test here runs against the fake of `tests/fake_endpoint.rs` — a
//! `TcpListener` on the loopback — and **no test reaches the network**. The
//! key in a test is a **marker** in a key source that counts how many times it
//! was asked; it is never a real key and never in a file.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_ai::http::UreqClient;
use emuterra_ai::profile::Profile;
use emuterra_ai::provider::anthropic::{messages_url, AnthropicProvider};
use emuterra_ai::provider::{CompletionRequest, KeySource, Provider, ProviderError, SseDecoder};
use emuterra_secrets::Secret;

use crate::fake_endpoint;

use fake_endpoint::{FakeEndpoint, FakeResponse};

/// The marker of the key — never a real key.
const MARKER_KEY: &str = "MARKER-KEY-123";

/// A key source that **counts** how many times it was asked.
struct MarkerKey {
    asked: AtomicUsize,
}

impl MarkerKey {
    /// A source with the marker in it.
    fn new() -> MarkerKey {
        MarkerKey {
            asked: AtomicUsize::new(0),
        }
    }

    /// How many times the key was asked for.
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl KeySource for MarkerKey {
    fn key(&self) -> Option<Secret> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Some(Secret::new(MARKER_KEY))
    }
}

/// A profile for the fake, with the marker key.
fn profile_for(endpoint: &str) -> Profile {
    Profile {
        provider: "anthropic".to_string(),
        model: "claude-opus-5-5".to_string(),
        endpoint: endpoint.to_string(),
        api_key_ref: "emuterra.ai.default.anthropic".to_string(),
        max_tokens: None,
        temperature: None,
        stream: true,
        context_window: None,
        vision: false,
    }
}

/// A provider over the **real** client and the fake endpoint.
fn provider_for(endpoint: &str, key: Arc<MarkerKey>) -> (AnthropicProvider, Arc<MarkerKey>) {
    let provider = AnthropicProvider::new(
        profile_for(endpoint),
        Arc::new(UreqClient::new(5_000)),
        key.clone(),
    );
    (provider, key)
}

/// The request carries the **key** and the **model**, and the answer comes
/// back.
///
/// The assertion is on the bytes the fake recorded — the request line, the
/// header that carries the key and the body that carries the model — because
/// "the provider sent the key" is a claim about the wire and not about the
/// provider's internals.
#[test]
fn the_request_carries_the_key_and_the_model() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-5",
            "content":[{"type":"text","text":"Hello"}],"stop_reason":"end_turn",
            "usage":{"input_tokens":7,"output_tokens":2}}"#,
    ));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let answer = provider
        .complete(&CompletionRequest::new("hello"))
        .expect("the fake answers");

    assert_eq!(answer.text, "Hello");
    assert_eq!(answer.model, "claude-opus-5-5");
    assert_eq!(answer.stop_reason.as_deref(), Some("end_turn"));
    assert_eq!(answer.input_tokens, Some(7));

    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        request.starts_with("POST /v1/messages HTTP/1.1"),
        "the request line is wrong: {request}"
    );
    assert!(
        request
            .to_lowercase()
            .contains(&format!("x-api-key: {}", MARKER_KEY.to_lowercase())),
        "the key is not in the request: {request}"
    );
    assert!(
        request.contains("\"model\":\"claude-opus-5-5\""),
        "the model is not in the body: {request}"
    );
    assert!(
        request.contains("\"content\":\"hello\""),
        "the prompt is not in the body: {request}"
    );
}

/// A stream is assembled from the events.
///
/// The fake writes the answer in **three pieces**, so the decoder has to hold
/// the event that the chunk boundary cut in half — a decoder that read the
/// whole body first would not be a decoder.
#[test]
fn a_stream_is_assembled_from_the_events() {
    let body = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"model\":\"claude-opus-5-5\",\"content\":[],\"role\":\"assistant\"}}\n",
        "\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n",
        "\n",
        "event: ping\n",
        "data: {\"type\":\"ping\"}\n",
        "\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n",
        "\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\", world\"}}\n",
        "\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n",
        "\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n",
        "\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n",
        "\n"
    );
    let fake = FakeEndpoint::start(FakeResponse::sse(body).in_pieces(3));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let mut text = String::new();
    let mut stream = provider
        .stream(&CompletionRequest::new("hello"))
        .expect("the fake answers");
    for piece in stream.by_ref() {
        let piece = piece.expect("every piece is a piece");
        text.push_str(&piece.text);
    }

    assert_eq!(text, "Hello, world");
    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        request.contains("\"stream\":true"),
        "the body does not ask for a stream: {request}"
    );
}

/// A malformed stream is an **error**, not a panic.
///
/// The event's data is not JSON at all. A provider that assumed the shape
/// would panic in the middle of a stream — on the thread that draws the
/// window — and the answer so far would be lost with it.
#[test]
fn a_malformed_stream_is_an_error_not_a_panic() {
    let body = concat!(
        "event: content_block_delta\n",
        "data: this is not json\n",
        "\n"
    );
    let fake = FakeEndpoint::start(FakeResponse::sse(body));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let mut stream = provider
        .stream(&CompletionRequest::new("hello"))
        .expect("the fake answers");
    let mut failure = None;
    for piece in stream.by_ref() {
        match piece {
            Ok(_) => {}
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }

    match failure {
        Some(ProviderError::MalformedStream { detail }) => {
            assert!(
                detail.contains("not JSON"),
                "the reason does not say what is wrong: {detail}"
            );
        }
        Some(other) => panic!("the failure is not the malformed stream: {other}"),
        None => panic!("the malformed stream was not an error"),
    }
}

/// The endpoint is the **profile's own**.
///
/// The profile's endpoint, or the provider's own base URL when the profile
/// names none — and the path of the Messages API in both cases.
#[test]
fn the_endpoint_is_the_profile_s_own() {
    assert_eq!(
        messages_url(""),
        "https://api.anthropic.com/v1/messages",
        "a profile that names no endpoint gets the provider's own"
    );
    assert_eq!(
        messages_url("http://127.0.0.1:1234"),
        "http://127.0.0.1:1234/v1/messages",
        "the path of the Messages API is appended to the endpoint"
    );
    assert_eq!(
        messages_url("http://127.0.0.1:1234/"),
        "http://127.0.0.1:1234/v1/messages",
        "a trailing slash does not make a double one"
    );
    assert_eq!(
        messages_url("http://127.0.0.1:1234/v1/messages"),
        "http://127.0.0.1:1234/v1/messages",
        "an endpoint that already carries the path is left alone"
    );

    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for("http://127.0.0.1:1234", key);
    assert_eq!(provider.url(), "http://127.0.0.1:1234/v1/messages");
}

/// **The key goes to the profile's own endpoint and nowhere else.**
///
/// A profile whose endpoint names another host is refused — and the refusal
/// happens **before** the key is read: the counter of the key source stays at
/// **zero**. A program that reads the key and then decides not to send it has
/// still put the key in its hands.
#[test]
fn the_key_is_sent_only_to_the_profile_s_own_endpoint() {
    let key = Arc::new(MarkerKey::new());
    let (provider, key) = provider_for("https://example.com", key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("another host is refused");

    match error {
        ProviderError::EndpointRefused { endpoint, reason } => {
            assert_eq!(endpoint, "https://example.com");
            assert!(
                reason.contains("example.com"),
                "the reason names the host the key would have gone to: {reason}"
            );
        }
        other => panic!("the refusal is not the endpoint's: {other}"),
    }
    assert_eq!(
        key.asked(),
        0,
        "the key was read {asked} time(s) — the endpoint is refused **before** the key is read",
        asked = key.asked()
    );
}

/// A **local** profile sends no key at all.
///
/// A local server (Ollama, vLLM, LM Studio) asks for no key, and a request
/// that carried one would hand it to a server that never wanted it.
#[test]
fn a_local_profile_sends_no_key() {
    let fake = FakeEndpoint::start(FakeResponse::json(r#"{"content":[]}"#));
    let key = Arc::new(MarkerKey::new());
    let mut profile = profile_for(&fake.url(""));
    profile.api_key_ref = String::new();
    let provider = AnthropicProvider::new(profile, Arc::new(UreqClient::new(5_000)), key.clone());

    provider
        .complete(&CompletionRequest::new("hello"))
        .expect("the fake answers");

    assert_eq!(key.asked(), 0, "a local profile must not ask for a key");
    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        !request.to_lowercase().contains("x-api-key"),
        "a local profile must not send a key: {request}"
    );
}

/// A **redirect is refused**, and the key does not go with it.
///
/// The endpoint rule allows the loopback — that is where the fake of the tests
/// lives and where a local proxy would live — so a server on the loopback can
/// answer with a `302` and a `location` that names **another** host. The
/// client follows no redirect, and the provider refuses the answer that names
/// one: the redirect's target is **never** sent a request, and the key is
/// never in its record.
///
/// The claim is on the **second** server's record: it is the one that would
/// have received the key.
#[test]
fn a_redirect_is_refused_and_the_key_does_not_go_with_it() {
    let target = FakeEndpoint::start(FakeResponse::json("{}"));
    let fake = FakeEndpoint::start(FakeResponse::redirect(&target.url("/v1/messages")));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a redirect is not an answer");

    match error {
        ProviderError::EndpointRefused { endpoint, reason } => {
            assert!(
                endpoint.contains("127.0.0.1"),
                "the refusal does not name the redirect's target: {endpoint}"
            );
            assert!(
                reason.contains("redirect"),
                "the reason does not say that it is a redirect: {reason}"
            );
        }
        other => panic!("the failure is not the redirect's: {other}"),
    }

    let record = target.recorded();
    assert!(
        record.is_empty(),
        "the redirect's target saw {n} request(s) — and the key would have been in one of \
         them: {record:?}",
        n = record.len()
    );
}

/// A redirect to a host the endpoint rule does not allow is refused **by
/// name**.
///
/// The loopback is allowed and the provider's own host is allowed; anything
/// else is not, and the reason says so — a person has to be able to see
/// *where* the key would have gone.
#[test]
fn a_redirect_to_a_stranger_s_host_is_refused_by_name() {
    let fake = FakeEndpoint::start(FakeResponse::redirect("https://example.com/v1/messages"));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a redirect is not an answer");

    match error {
        ProviderError::EndpointRefused { endpoint, reason } => {
            assert_eq!(endpoint, "https://example.com/v1/messages");
            assert!(
                reason.contains("example.com"),
                "the reason does not name the host: {reason}"
            );
            assert!(
                reason.contains("loopback"),
                "the reason does not name the rule: {reason}"
            );
        }
        other => panic!("the failure is not the redirect's: {other}"),
    }
}

/// An error body that is **not ASCII** is an error, and not a panic.
///
/// The body of an error is the provider's own text, and it is arbitrary text
/// from the network. The provider truncates it — and a truncation that lands
/// in the middle of a multi-byte character **panicked**, which is a crash on
/// the thread that draws the window (the AI call runs on a worker, so the
/// panic killed the worker and the answer with it).
#[test]
fn a_non_ascii_error_body_is_an_error_and_not_a_panic() {
    let mut body = "a".repeat(399);
    // The two bytes of the `é` are at 399 and 400 — the truncation at 400
    // lands **inside** the character.
    body.push('é');
    body.push_str(" and the rest of the provider's own words");
    let fake = FakeEndpoint::start(FakeResponse::error(429, &body));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a 429 is not an answer");

    match error {
        ProviderError::Status { status, body } => {
            assert_eq!(status, 429);
            assert!(
                body.len() <= 400,
                "the body was not truncated: {} bytes",
                body.len()
            );
            assert!(
                body.ends_with('a'),
                "the truncation cut in the middle of a character: {body:?}"
            );
        }
        other => panic!("the failure is not the status: {other}"),
    }
}

/// A server that **never answers** fails inside the bound.
///
/// The timeout is not optional: a client that can be built with **no**
/// timeout is a client that hangs the worker for ever, and the AI call runs on
/// a worker — the window's thread must not block on a model.
#[test]
fn a_server_that_never_answers_fails_inside_the_bound() {
    let fake = FakeEndpoint::start(FakeResponse::hanging());
    let key = Arc::new(MarkerKey::new());
    let provider = AnthropicProvider::new(
        profile_for(&fake.url("")),
        Arc::new(UreqClient::new(300)),
        key.clone(),
    );

    let started = Instant::now();
    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a server that never answers has no answer");
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_secs(5),
        "the call took {elapsed:?} — the timeout did not stop it"
    );
    match error {
        ProviderError::Transport(detail) => {
            assert!(
                !detail.trim().is_empty(),
                "the failure has no sentence: {detail}"
            );
        }
        other => panic!("the failure is not the transport's: {other}"),
    }
}

/// A character that a chunk boundary cuts in half is **not** corrupted.
///
/// The decoder used to decode **each chunk** on its own, so the half of a
/// multi-byte character at the end of the first chunk was replaced **before**
/// the second chunk arrived — the `é` of `café` became **two** U+FFFD. The
/// JSON stayed valid, so no error was raised and the person read mojibake
/// instead of the model's answer. With a 4096-byte read buffer and any
/// non-ASCII output, the boundary lands inside a character routinely.
#[test]
fn a_character_that_a_chunk_boundary_cuts_in_half_is_not_corrupted() {
    let event = concat!(
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",",
        "\"text\":\"café €\"}}\n",
        "\n"
    );
    let bytes = event.as_bytes();
    // The boundary is **inside** the two-byte `é`.
    let at = event.find('é').expect("the event has the character") + 1;

    let mut decoder = SseDecoder::new();
    let mut events = decoder.push(&bytes[..at]);
    events.extend(decoder.push(&bytes[at..]));
    events.extend(decoder.finish());

    assert_eq!(events.len(), 1, "the event was not decoded: {events:?}");
    assert!(
        events[0].data.contains("café €"),
        "the text is corrupted: {}",
        events[0].data
    );
}

/// A stream that ends in the middle of an event is **an error**, not a
/// half-answer.
///
/// The decoder's `finish()` hands back the event that was cut, and its JSON is
/// cut with it — so the provider turns it into a malformed stream and the
/// caller sees the text that came before it **and** the error. The doc of
/// `finish()` used to say the opposite ("it is dropped, and the caller sees
/// what came before it"), and a comment that lies is a defect in a file the
/// reader trusts.
#[test]
fn a_stream_that_is_cut_in_the_middle_of_an_event_is_an_error() {
    let body = concat!(
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",",
        "\"text\":\"Hello\"}}\n",
        "\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_del"
    );
    let fake = FakeEndpoint::start(FakeResponse::sse(body));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let mut text = String::new();
    let mut failure = None;
    let mut stream = provider
        .stream(&CompletionRequest::new("hello"))
        .expect("the fake answers");
    for piece in stream.by_ref() {
        match piece {
            Ok(chunk) => text.push_str(&chunk.text),
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }

    assert_eq!(text, "Hello", "the text that came before the cut is kept");
    match failure {
        Some(ProviderError::MalformedStream { detail }) => {
            assert!(
                detail.contains("not JSON"),
                "the reason does not say what is wrong: {detail}"
            );
        }
        Some(other) => panic!("the failure is not the malformed stream: {other}"),
        None => panic!("a cut stream is not an answer"),
    }
}

/// A status that is not a success is an **error with the status in it**.
///
/// The client hands the status over as **data** (the seam does not turn a 4xx
/// into a transport error), and the provider turns it into a fault that names
/// the status — the retry of a 429 belongs to the caller, which
/// cannot act on a status it never saw.
#[test]
fn a_status_that_is_not_a_success_is_an_error_with_the_status_in_it() {
    let fake = FakeEndpoint::start(FakeResponse::error(
        429,
        "{\"error\":{\"type\":\"rate_limit_error\"}}",
    ));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url(""), key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a 429 is not an answer");

    match error {
        ProviderError::Status { status, body } => {
            assert_eq!(status, 429);
            assert!(
                body.contains("rate_limit_error"),
                "the provider's own words are not in the error: {body}"
            );
        }
        other => panic!("the failure is not the status: {other}"),
    }
}

/// An image goes out as the provider's **image block**, beside the text block.
/// The body is read off the fake's recording; no network.
#[test]
fn an_image_is_sent_as_the_providers_image_block() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-5",
            "content":[{"type":"text","text":"A cat"}],"stop_reason":"end_turn",
            "usage":{"input_tokens":7,"output_tokens":2}}"#,
    ));
    let (provider, _key) = provider_for(&fake.url(""), Arc::new(MarkerKey::new()));
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
    let mut request = CompletionRequest::new("what is this?");
    request.images.push(emuterra_ai::ImageBlock::new(
        emuterra_ai::MediaType::Png,
        png.to_vec(),
    ));
    provider.complete(&request).expect("the fake answers");

    let recorded = fake.last_request().expect("a request was sent");
    let body = recorded.split("\r\n\r\n").nth(1).expect("the body");
    let value: serde_json::Value = serde_json::from_str(body).expect("the body is JSON");
    let content = &value["messages"][0]["content"];
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[0]["text"], "what is this?");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["source"]["type"], "base64");
    assert_eq!(content[1]["source"]["media_type"], "image/png");
    assert_eq!(
        content[1]["source"]["data"],
        emuterra_ai::encode_base64(&png)
    );
}
