//! The **provider** — the trait the model's I/O is written against.
//!
//! The provider is a trait with **two implementations**: `AnthropicProvider`
//! (the Messages API) and `OpenAiProvider` (Chat Completions — which is also
//! what Ollama, vLLM, LM Studio, llama.cpp, OpenRouter, Groq and Together
//! speak, so "any LLM" is one implementation and a different base URL).
//!
//! ## The wire details are recorded in the provider's own file
//!
//! A provider written from memory is a provider that fails on the first call.
//!
//! ## The key is read **only for the call**
//!
//! The key comes from a [`KeySource`] — a trait, because the keychain fills it
//! in (elsewhere) and because a test needs a source that
//! **counts how many times it was asked**.

use std::fmt;

use emuterra_secrets::Secret;

use crate::vision::ImageBlock;

pub mod anthropic;
pub mod openai;

pub use anthropic::{AnthropicProvider, SseDecoder, SseEvent};
pub use openai::OpenAiProvider;

/// **Where the key comes from.**
///
/// The key is **never** in the profile file and never in a `Debug`: it is in
/// the keychain, under the reference the profile names. The trait is what
/// lets the provider ask for it **at the moment of the call** and drop it
/// afterwards.
pub trait KeySource: Send + Sync {
    /// The key, or `None` when there is none.
    ///
    /// `None` is a normal answer and not a fault: "no key = no AI, the
    /// application works normally".
    fn key(&self) -> Option<Secret>;
}

/// A key source that never has a key — for a **local** profile, which asks for
/// no key at all.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoKey;

impl KeySource for NoKey {
    fn key(&self) -> Option<Secret> {
        None
    }
}

/// What the program asks for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompletionRequest {
    /// The prompt.
    pub prompt: String,
    /// The system prompt, when there is one.
    pub system: Option<String>,
    /// The ceiling of the answer, in tokens. `None` = the provider's own.
    pub max_tokens: Option<u32>,
    /// The sampling temperature. `None` = the provider's own.
    pub temperature: Option<f32>,
    /// The images that go with the prompt.
    ///
    /// They are blocks **beside** the prompt and never inside it: with no
    /// image the request is the text request it always was.
    pub images: Vec<ImageBlock>,
}

impl CompletionRequest {
    /// A request with a prompt and nothing else.
    pub fn new(prompt: impl Into<String>) -> CompletionRequest {
        CompletionRequest {
            prompt: prompt.into(),
            ..CompletionRequest::default()
        }
    }
}

/// The whole answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Completion {
    /// The text of the answer.
    pub text: String,
    /// The model that answered — the provider's own answer, not the one the
    /// profile asked for: a provider may answer with another model.
    pub model: String,
    /// Why the answer stopped, when the provider says.
    pub stop_reason: Option<String>,
    /// The tokens the prompt cost, when the provider says.
    pub input_tokens: Option<u64>,
    /// The tokens the answer cost, when the provider says.
    pub output_tokens: Option<u64>,
    /// The **tool calls** the answer carries, when the model asked for any.
    ///
    /// The field is here and not in the provider's own answer type because a
    /// caller that asks a provider for an answer must not have to know which
    /// provider it is: the OpenAI shape's `tool_calls` and the Anthropic
    /// shape's `tool_use` are **different things on the wire** and **one
    /// thing** here.
    pub tool_calls: Vec<ToolCall>,
}

/// **A call to a tool**, as the model asked for it.
///
/// The name and the arguments are the model's own words: the arguments are a
/// **string** of JSON and not a parsed value, because the documentation says
/// the model does not always generate valid JSON and the program that calls
/// the tool has to validate it (`ChatCompletionMessageToolCall` in the
/// provider's own schema).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolCall {
    /// The call's own id — the answer that carries it names it, and the
    /// answer of a tool names it back.
    pub id: String,
    /// The name of the tool the model wants called.
    pub name: String,
    /// The arguments, as the model wrote them: a **string** of JSON.
    pub arguments: String,
}

/// A piece of a streamed answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chunk {
    /// The text of this piece.
    pub text: String,
}

/// Everything that can go wrong in a call.
///
/// The variants are **facts** and not sentences, and each one is a decision:
/// an endpoint that is refused is refused **before** the key is read, a
/// missing key is a normal state of the program, and a malformed answer is a
/// fault of the provider's own shape — never a panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The endpoint is not the provider's own, so the key is not sent to it and
    /// **nothing is read from the keychain**.
    ///
    /// The reason is in the message, and it names the host — a person has to
    /// be able to see *where* the key would have gone.
    EndpointRefused { endpoint: String, reason: String },
    /// The profile needs a key and there is none.
    NoKey,
    /// The transport failed.
    Transport(String),
    /// The provider answered with a status that is not a success. The body is
    /// the provider's own error text, **truncated** — it is somebody else's
    /// words and it can be long.
    Status { status: u16, body: String },
    /// The answer is not the shape the provider's documentation describes.
    Malformed { detail: String },
    /// The stream is not the shape the provider's documentation describes.
    MalformedStream { detail: String },
    /// The provider sent an error **inside** the stream.
    StreamError { kind: String, message: String },
}

impl ProviderError {
    /// The **catalogue row** that says this fault, and the arguments it takes.
    ///
    /// The crate does **not** read the catalogue itself: it names the row and
    /// the data, and the front end that speaks the language reads the row.
    pub fn sentence(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        Some(match self {
            Self::EndpointRefused { endpoint, reason } => {
                if endpoint.is_empty() {
                    (
                        "fault.ai.provider.endpoint-refused",
                        vec![("reason", reason.clone())],
                    )
                } else {
                    (
                        "fault.ai.provider.endpoint-refused-named",
                        vec![("endpoint", endpoint.clone()), ("reason", reason.clone())],
                    )
                }
            }
            Self::NoKey => ("fault.ai.provider.no-key", vec![]),
            Self::Transport(detail) => (
                "fault.ai.provider.transport",
                vec![("detail", detail.clone())],
            ),
            Self::Status { status, body } => {
                if body.is_empty() {
                    (
                        "fault.ai.provider.status",
                        vec![("status", status.to_string())],
                    )
                } else {
                    (
                        "fault.ai.provider.status-body",
                        vec![("status", status.to_string()), ("body", body.clone())],
                    )
                }
            }
            Self::Malformed { detail } => (
                "fault.ai.provider.malformed",
                vec![("detail", detail.clone())],
            ),
            Self::MalformedStream { detail } => (
                "fault.ai.provider.malformed-stream",
                vec![("detail", detail.clone())],
            ),
            Self::StreamError { kind, message } => (
                "fault.ai.provider.stream-error",
                vec![("kind", kind.clone()), ("message", message.clone())],
            ),
        })
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EndpointRefused { endpoint, reason } => {
                if endpoint.is_empty() {
                    write!(f, "the endpoint is refused: {reason}")
                } else {
                    write!(f, "the endpoint {endpoint} is refused: {reason}")
                }
            }
            Self::NoKey => write!(f, "there is no API key for this profile"),
            Self::Transport(detail) => write!(f, "the call failed: {detail}"),
            Self::Status { status, body } => {
                if body.is_empty() {
                    write!(f, "the provider answered with the status {status}")
                } else {
                    write!(f, "the provider answered with the status {status}: {body}")
                }
            }
            Self::Malformed { detail } => write!(f, "the answer is not as expected: {detail}"),
            Self::MalformedStream { detail } => {
                write!(f, "the stream is not as expected: {detail}")
            }
            Self::StreamError { kind, message } => {
                write!(f, "the provider reported {kind}: {message}")
            }
        }
    }
}

impl std::error::Error for ProviderError {}

/// **The provider.**
///
/// Three methods, and no more: what the provider is called, what models it can
/// name, and the two ways of asking for an answer.
pub trait Provider: Send + Sync {
    /// The provider's name — the one the profile file names.
    fn name(&self) -> &str;

    /// The models this provider can name.
    ///
    /// **The provider holds no model id of its own**: the model is **data** in
    /// `ai.toml`, and a new model is an edit of the file and not a release. So
    /// the list is what the profile names.
    fn models(&self) -> Vec<String>;

    /// The whole answer, in one piece.
    fn complete(&self, request: &CompletionRequest) -> Result<Completion, ProviderError>;

    /// The answer in pieces, as they arrive.
    ///
    /// The iterator is the honest shape: a caller that prints the pieces as
    /// they come shows the tokens as the model writes them, and a caller that
    /// wants the whole answer collects them.
    fn stream(
        &self,
        request: &CompletionRequest,
    ) -> Result<Box<dyn Iterator<Item = Result<Chunk, ProviderError>> + Send>, ProviderError>;
}
