//! The **`openai` provider**, against the fake endpoint.
//!
//! Every test here runs against the fake of `tests/fake_endpoint.rs` — a
//! `TcpListener` on the loopback — and **no test reaches the network**. The
//! key in a test is a **marker** in a key source that counts how many times it
//! was asked; it is never a real key and never in a file.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use emuterra_ai::http::UreqClient;
use emuterra_ai::profile::Profile;
use emuterra_ai::provider::openai::{chat_url, models_url, OpenAiProvider};
use emuterra_ai::provider::{CompletionRequest, KeySource, Provider, ProviderError};
use emuterra_ai::DEFAULT_AI_TOML;
use emuterra_secrets::Secret;

use crate::fake_endpoint;

use fake_endpoint::{FakeEndpoint, FakeResponse, Fault};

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
        provider: "openai".to_string(),
        model: "llama3.1:70b".to_string(),
        endpoint: endpoint.to_string(),
        api_key_ref: "emuterra.ai.default.openai".to_string(),
        max_tokens: None,
        temperature: None,
        stream: true,
        context_window: None,
        vision: false,
    }
}

/// A provider over the **real** client and the fake endpoint.
fn provider_for(endpoint: &str, key: Arc<MarkerKey>) -> (OpenAiProvider, Arc<MarkerKey>) {
    let provider = OpenAiProvider::new(
        profile_for(endpoint),
        Arc::new(UreqClient::new(5_000)),
        key.clone(),
    );
    (provider, key)
}

/// The request carries the **model**, the **prompt** and the **key**, and the
/// answer comes back.
///
/// The assertion is on the bytes the fake recorded — the request line, the
/// header that carries the key and the body that carries the model — because
/// "the provider sent the model" is a claim about the wire and not about the
/// provider's internals.
#[test]
fn the_openai_request_carries_the_model() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"id":"chatcmpl-1","object":"chat.completion","created":1,"model":"llama3.1:70b",
            "choices":[{"index":0,"message":{"role":"assistant","content":"Hello"},
            "finish_reason":"stop"}],
            "usage":{"prompt_tokens":7,"completion_tokens":2,"total_tokens":9}}"#,
    ));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url("/v1"), key);

    let answer = provider
        .complete(&CompletionRequest::new("hello"))
        .expect("the fake answers");

    assert_eq!(answer.text, "Hello");
    assert_eq!(answer.model, "llama3.1:70b");
    assert_eq!(answer.stop_reason.as_deref(), Some("stop"));
    assert_eq!(answer.input_tokens, Some(7));
    assert_eq!(answer.output_tokens, Some(2));

    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        request.starts_with("POST /v1/chat/completions HTTP/1.1"),
        "the request line is wrong: {request}"
    );
    assert!(
        request.to_lowercase().contains(&format!(
            "authorization: bearer {}",
            MARKER_KEY.to_lowercase()
        )),
        "the key is not in the request: {request}"
    );
    assert!(
        request.contains("\"model\":\"llama3.1:70b\""),
        "the model is not in the body: {request}"
    );
    assert!(
        request.contains("\"role\":\"user\""),
        "the prompt is not in the body: {request}"
    );
    assert!(
        request.contains("\"content\":\"hello\""),
        "the prompt is not in the body: {request}"
    );
}

/// **The local endpoint is the profile's own base URL.**
///
/// One implementation and a different address: the path of the Chat
/// Completions API is appended to the profile's own endpoint, and the
/// provider's own base URL is used only when the profile names none.
///
/// **Ignoring the base URL** makes this test
/// go red: the request would go to `api.openai.com` and never to the local
/// server.
#[test]
fn a_local_endpoint_is_the_profile_s_own_base_url() {
    assert_eq!(
        chat_url(""),
        "https://api.openai.com/v1/chat/completions",
        "a profile that names no endpoint gets the provider's own"
    );
    assert_eq!(
        chat_url("http://127.0.0.1:1234/v1"),
        "http://127.0.0.1:1234/v1/chat/completions",
        "the path of the API is appended to the endpoint"
    );
    assert_eq!(
        chat_url("http://127.0.0.1:1234/v1/"),
        "http://127.0.0.1:1234/v1/chat/completions",
        "a trailing slash does not make a double one"
    );
    assert_eq!(
        chat_url("http://127.0.0.1:1234/v1/chat/completions"),
        "http://127.0.0.1:1234/v1/chat/completions",
        "an endpoint that already carries the path is left alone"
    );

    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"model":"llama3.1:70b","choices":[{"index":0,"message":{"role":"assistant","content":"Hi"}}]}"#,
    ));
    let mut profile = profile_for(&fake.url("/v1"));
    profile.api_key_ref = String::new();
    let provider = OpenAiProvider::new(
        profile,
        Arc::new(UreqClient::new(5_000)),
        Arc::new(MarkerKey::new()),
    );

    assert_eq!(
        provider.url(),
        format!("{}/chat/completions", fake.url("/v1")),
        "the local endpoint is the profile's own base URL"
    );

    provider
        .complete(&CompletionRequest::new("hello"))
        .expect("the fake answers");

    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        request.starts_with("POST /v1/chat/completions HTTP/1.1"),
        "the request did not go to the local server: {request}"
    );
}

/// **The models of a local endpoint are listed.**
///
/// The listing is `GET /v1/models`, and it is the one request that is not a
/// completion: it is how a person finds out what a local server can answer
/// with. The ids are the ones the server sent, in its order.
#[test]
fn the_models_of_a_local_endpoint_are_listed() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"object":"list","data":[
            {"id":"llama3.1:70b","object":"model","created":1,"owned_by":"library"},
            {"id":"qwen2.5:14b","object":"model","created":2,"owned_by":"library"}]}"#,
    ));
    let mut profile = profile_for(&fake.url("/v1"));
    profile.api_key_ref = String::new();
    let provider = OpenAiProvider::new(
        profile,
        Arc::new(UreqClient::new(5_000)),
        Arc::new(MarkerKey::new()),
    );

    let models = provider.list_models().expect("the fake answers");

    assert_eq!(
        models,
        vec!["llama3.1:70b".to_string(), "qwen2.5:14b".to_string()],
        "the listing is not the server's own list"
    );
    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        request.starts_with("GET /v1/models HTTP/1.1"),
        "the listing did not come from the models path: {request}"
    );
}

/// **A tool call is parsed.**
///
/// The OpenAI shape's `tool_calls` is **not** the Anthropic shape's
/// `tool_use`, and the two are different things: the call carries an id, a
/// type and a function with a name and **the arguments as a string of JSON**.
#[test]
fn a_tool_call_is_parsed() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"id":"chatcmpl-2","object":"chat.completion","model":"llama3.1:70b",
            "choices":[{"index":0,"message":{"role":"assistant","content":null,
            "tool_calls":[{"id":"call_1","type":"function",
            "function":{"name":"explain_error","arguments":"{\"line\":42}"}}]},
            "finish_reason":"tool_calls"}]}"#,
    ));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url("/v1"), key);

    let answer = provider
        .complete(&CompletionRequest::new("what failed?"))
        .expect("the fake answers");

    assert_eq!(
        answer.tool_calls.len(),
        1,
        "the tool call was not parsed: {:?}",
        answer.tool_calls
    );
    let call = &answer.tool_calls[0];
    assert_eq!(call.id, "call_1");
    assert_eq!(call.name, "explain_error");
    assert_eq!(
        call.arguments, "{\"line\":42}",
        "the arguments are the model's own string of JSON"
    );
    assert_eq!(
        answer.stop_reason.as_deref(),
        Some("tool_calls"),
        "the reason the answer stopped is the provider's own"
    );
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

/// **The listing is refused the same way.**
///
/// The rule is not "the completion is careful": it is "the key is not read
/// for an endpoint that is not the provider's own", and the listing is a call
/// like any other.
#[test]
fn the_listing_of_another_host_is_refused_before_the_key_is_read() {
    let key = Arc::new(MarkerKey::new());
    let (provider, key) = provider_for("https://example.com", key);

    let error = provider.list_models().expect_err("another host is refused");

    assert!(
        matches!(error, ProviderError::EndpointRefused { .. }),
        "the refusal is not the endpoint's: {error}"
    );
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
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"model":"llama3.1:70b","choices":[{"index":0,"message":{"role":"assistant","content":"Hi"}}]}"#,
    ));
    let key = Arc::new(MarkerKey::new());
    let mut profile = profile_for(&fake.url("/v1"));
    profile.api_key_ref = String::new();
    let provider = OpenAiProvider::new(profile, Arc::new(UreqClient::new(5_000)), key.clone());

    provider
        .complete(&CompletionRequest::new("hello"))
        .expect("the fake answers");

    assert_eq!(key.asked(), 0, "a local profile must not ask for a key");
    let request = fake.last_request().expect("the fake was sent a request");
    assert!(
        !request.to_lowercase().contains("authorization"),
        "a local profile must not send a key: {request}"
    );
}

/// A stream is assembled from the chunks.
///
/// The fake writes the answer in **three pieces**, so the decoder has to hold
/// the frame that the chunk boundary cut in half — a decoder that read the
/// whole body first would not be a decoder. The stream ends with the literal
/// `data: [DONE]`.
#[test]
fn a_stream_is_assembled_from_the_chunks() {
    let body = concat!(
        "data: {\"id\":\"chatcmpl-3\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\"}}]}\n",
        "\n",
        "data: {\"id\":\"chatcmpl-3\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"}}]}\n",
        "\n",
        "data: {\"id\":\"chatcmpl-3\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\", world\"}}]}\n",
        "\n",
        "data: {\"id\":\"chatcmpl-3\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n",
        "\n",
        "data: [DONE]\n",
        "\n"
    );
    let fake = FakeEndpoint::start(FakeResponse::sse(body).in_pieces(3));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url("/v1"), key);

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
/// The frame's data is not JSON at all. A provider that assumed the shape
/// would panic in the middle of a stream — on the thread that draws the
/// window — and the answer so far would be lost with it.
#[test]
fn a_malformed_stream_is_an_error_not_a_panic() {
    let body = concat!(
        "data: {\"id\":\"chatcmpl-4\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"}}]}\n",
        "\n",
        "data: this is not json\n",
        "\n"
    );
    let fake = FakeEndpoint::start(FakeResponse::sse(body));
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url("/v1"), key);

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

/// A status that is not a success is an **error with the status in it**.
///
/// The client hands the status over as **data** (the seam does not turn a 4xx
/// into a transport error), and the provider turns it into a fault that names
/// the status — the retry of a 429 belongs to the caller, which
/// cannot act on a status it never saw.
#[test]
fn a_status_that_is_not_a_success_is_an_error_with_the_status_in_it() {
    let fake = FakeEndpoint::start(FakeResponse {
        status: 401,
        content_type: "application/json".to_string(),
        body: b"{\"error\":{\"message\":\"invalid api key\"}}".to_vec(),
        pieces: 1,
        headers: Vec::new(),
        fault: Fault::Answer,
    });
    let key = Arc::new(MarkerKey::new());
    let (provider, _key) = provider_for(&fake.url("/v1"), key);

    let error = provider
        .complete(&CompletionRequest::new("hello"))
        .expect_err("a 401 is not an answer");

    match error {
        ProviderError::Status { status, body } => {
            assert_eq!(status, 401);
            assert!(
                body.contains("invalid api key"),
                "the provider's own words are not in the error: {body}"
            );
        }
        other => panic!("the failure is not the status: {other}"),
    }
}

/// The **listing's** URL is the profile's own base URL and the listing's path.
///
/// It is the same base as the completion's and **one** rule: a listing that
/// went somewhere else would be a listing of another server's models.
#[test]
fn the_listing_url_is_the_profile_s_own_base_url() {
    assert_eq!(
        models_url(""),
        "https://api.openai.com/v1/models",
        "a profile that names no endpoint gets the provider's own"
    );
    assert_eq!(
        models_url("http://127.0.0.1:1234/v1"),
        "http://127.0.0.1:1234/v1/models",
        "the listing's path is appended to the endpoint"
    );
    assert_eq!(
        models_url("http://127.0.0.1:1234/v1/models"),
        "http://127.0.0.1:1234/v1/models",
        "an endpoint that already carries the path is left alone"
    );
}

/// **The local profile of `ai.toml`'s example is this provider.**
///
/// The template carries the `local` profile as a **commented example** (a
/// local server is a normal thing to point the assistant at, and a file
/// nobody asked for is not written). The claim is that the example and the
/// code agree: the endpoint the template names is the one this provider
/// turns into the paths of the API — the same implementation and a different
/// base URL.
#[test]
fn the_template_s_local_profile_is_the_same_provider_with_another_base_url() {
    assert!(
        DEFAULT_AI_TOML.contains("provider = \"openai\""),
        "the template's local profile speaks this protocol: {DEFAULT_AI_TOML}"
    );
    let endpoint = quoted_after(DEFAULT_AI_TOML, "endpoint = ")
        .expect("the template's local profile names an endpoint — the local server's own address");
    assert_eq!(
        chat_url(&endpoint),
        "http://localhost:11434/v1/chat/completions",
        "the example's endpoint and the provider's paths do not agree"
    );
    assert_eq!(
        models_url(&endpoint),
        "http://localhost:11434/v1/models",
        "the example's endpoint and the listing's path do not agree"
    );
}

/// The text in quotes after a marker, in a text.
fn quoted_after(text: &str, marker: &str) -> Option<String> {
    let line = text.lines().find(|line| line.contains(marker))?;
    let rest = line.split_once(marker)?.1;
    let after = rest.split_once('"')?.1;
    let value = after.split_once('"')?.0;
    Some(value.to_string())
}

/// An image goes out as an `image_url` part with a base64 data URL.
#[test]
fn an_image_is_sent_as_an_image_url_part() {
    let fake = FakeEndpoint::start(FakeResponse::json(
        r#"{"id":"c1","model":"m","choices":[{"message":{"role":"assistant","content":"A cat"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}}"#,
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
    assert_eq!(content[1]["type"], "image_url");
    let url = content[1]["image_url"]["url"].as_str().expect("a url");
    assert_eq!(
        url,
        format!("data:image/png;base64,{}", emuterra_ai::encode_base64(&png))
    );
}
