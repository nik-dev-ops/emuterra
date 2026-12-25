//! The **HTTP seam**, as tests.
//!
//! The seam is the one place the program speaks to the network, and the claim
//! these tests make is about what the seam does with the **bytes it carries**:
//! a request that holds a key must be printable — other parts of the program (the
//! redaction, the audit, `emt ai test`) print requests — and a `Debug`
//! that prints the key is a key in every log file and every test failure.

use emuterra_ai::http::{HttpRequest, HttpResponse};

/// The marker of the key — never a real key.
const MARKER_KEY: &str = "MARKER-KEY-123";

/// The marker of the prompt — never a real prompt.
const MARKER_PROMPT: &str = "MARKER-PROMPT-456";

/// A request that carries a key and a prompt prints **neither**.
///
/// The `Debug` of a request prints the **names** of the headers and the
/// **length** of the body, and never their values: the response has carried
/// that rule since the seam was written, and a request that carries the key
/// is the one that matters.
#[test]
fn the_debug_of_a_request_never_prints_a_header_s_value() {
    let request = HttpRequest::new("https://api.anthropic.com/v1/messages")
        .with_header("x-api-key", MARKER_KEY)
        .with_header("content-type", "application/json")
        .with_body(format!("{{\"prompt\":\"{MARKER_PROMPT}\"}}"));

    let text = format!("{request:?}");

    assert!(
        !text.contains(MARKER_KEY),
        "the key is in the Debug of the request: {text}"
    );
    assert!(
        !text.contains(MARKER_PROMPT),
        "the prompt is in the Debug of the request: {text}"
    );
    assert!(
        text.contains("x-api-key"),
        "the header's **name** is not in the Debug — a person has to see what the request \
         carries: {text}"
    );
    assert!(
        text.contains("api.anthropic.com"),
        "the URL is not in the Debug: {text}"
    );
}

/// The `Debug` of a **response** prints the status and the **names** of the
/// headers, and never the body.
///
/// The rule is the seam's own and it was there first: an answer can carry the
/// session's text, and a `Debug` is what ends up in a test failure.
#[test]
fn the_debug_of_a_response_never_prints_a_header_s_value() {
    let response = HttpResponse::from_bytes(
        429,
        vec![("x-request-id".to_string(), MARKER_KEY.to_string())],
        MARKER_PROMPT.as_bytes().to_vec(),
    );

    let text = format!("{response:?}");

    assert!(
        !text.contains(MARKER_KEY),
        "the header's value is in the Debug of the response: {text}"
    );
    assert!(
        !text.contains(MARKER_PROMPT),
        "the body is in the Debug of the response: {text}"
    );
    assert!(
        text.contains("x-request-id") && text.contains("429"),
        "the status and the header's name are not in the Debug: {text}"
    );
}
