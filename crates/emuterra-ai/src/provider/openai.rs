//! The **`openai` provider** — the Chat Completions API.
//!
//! ## The wire details, recorded from the provider's own documentation
//!
//! They were read from the provider's own **OpenAPI description** — the machine-readable document
//! the provider publishes and its own libraries are generated from:
//! <https://github.com/openai/openai-openapi/blob/master/openapi.yaml> (the file is `openapi:
//! 3.1.0`, `info.version: 2.3.0`).
//!
//! | what | the value | where it was read |
//! |---|---|---|
//! | the base URL | `https://api.openai.com/v1` | the same (`servers`) |
//! | the request path | `POST /v1/chat/completions` | the same (`paths./chat/completions.post`) |
//! | the key's header | `Authorization: Bearer <the key>` | the same (the `curl` example of `createChatCompletion`) |
//! | the content's header | `Content-Type: application/json` | the same |
//! | the body | `{"model", "messages", "max_tokens"?, "temperature"?, "stream"?, "tools"?}` | the same (`CreateChatCompletionRequest`) |
//! | a message | `{"role": "user", "content": "<the text>"}` | the same (`ChatCompletionRequestMessage`) |
//! | the answer | `{"id", "object": "chat.completion", "created", "model", "choices": [{"index", "message": {"role", "content", "tool_calls"}, "finish_reason"}], "usage": {"prompt_tokens", "completion_tokens", "total_tokens"}}` | the same (the `curl` example's response) |
//! | a streamed chunk | `{"id", "object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {"content": "…"}}]}` | the same (`CreateChatCompletionStreamResponse`) |
//! | the end of a stream | `data: [DONE]` | the same (the description of `stream`) |
//! | a tool call | `{"id", "type": "function", "function": {"name", "arguments"}}` | the same (`ChatCompletionMessageToolCall`) |
//! | the model's listing | `GET /v1/models` → `{"object": "list", "data": [{"id", "object": "model", "created", "owned_by"}]}` | the same (`paths./models.get` and `ListModelsResponse`) |
//!
//! The stream is sent as **server-sent events**: a `data:` line and a blank
//! line, and **no** `event:` line — the name of the event is inside the JSON.
//! The frames are terminated by the literal `data: [DONE]`.
//!
//! ## The local endpoint is **one implementation and a different address**
//!
//! Ollama, vLLM, LM Studio, llama.cpp, OpenRouter, Groq and Together all speak this protocol, so a
//! local server is **the same provider with another base URL** — the profile's own `endpoint`. The
//! path of the API is appended to it, exactly as the `anthropic` provider appends the path of the
//! Messages API.
//!
//! ## The key goes to the provider's own endpoint and nowhere else
//!
//! **A local profile sends no key at all**: an empty `api_key_ref` means a
//! server on this machine that asks for no key, and a request that carried one
//! would hand it to a server that never wanted it. A **local** profile is
//! therefore **not** restricted to the loopback — there is no secret to
//! protect — and a local server on another machine of the network is a
//! normal thing to point the assistant at.
//!
//! ## What is **not** here
//!
//! * **The model ids.** The model is **data** in the profile file and this file holds none of them.
//! * **The `max_completion_tokens`.** The request carries `max_tokens`, which
//!   is the name every OpenAI-compatible server accepts — Ollama, vLLM, LM
//!   Studio and llama.cpp included. The provider's own schema carries **both**
//!   names, and a *reasoning* model of the provider's own wants the newer
//!   one; that is a known limit of this implementation and it is written down
//!   here rather than guessed at.
//! * **The tool calls of a *streamed* answer.** A streamed tool call arrives
//!   in fragments, and the `Chunk` this program shows carries text. The tool
//!   calls of a **whole** answer are parsed.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::{HttpClient, HttpRequest, HttpResponse};
use crate::profile::Profile;
use crate::provider::anthropic::{host_of, is_loopback, SseDecoder};
use crate::provider::{
    Chunk, Completion, CompletionRequest, KeySource, Provider, ProviderError, ToolCall,
};

/// The provider's own host.
pub const OPENAI_HOST: &str = "api.openai.com";

/// The provider's own base URL.
pub const OPENAI_BASE: &str = "https://api.openai.com/v1";

/// The path of the Chat Completions API.
pub const CHAT_PATH: &str = "/chat/completions";

/// The path of the model's listing.
pub const MODELS_PATH: &str = "/models";

/// The ceiling of an answer, in tokens, when the profile names none.
///
/// The API's own default is the provider's business and not a setting: a
/// profile that names one wins.
pub const DEFAULT_MAX_TOKENS: u32 = 4096;

/// The **`openai` provider** — and the **local** one.
pub struct OpenAiProvider {
    profile: Profile,
    client: Arc<dyn HttpClient>,
    key: Arc<dyn KeySource>,
}

impl OpenAiProvider {
    /// A provider for a profile, over a client and a key source.
    pub fn new(
        profile: Profile,
        client: Arc<dyn HttpClient>,
        key: Arc<dyn KeySource>,
    ) -> OpenAiProvider {
        OpenAiProvider {
            profile,
            client,
            key,
        }
    }

    /// **The URL the completion goes to.**
    ///
    /// The profile's own endpoint, or the provider's own base URL when the
    /// profile names none. The path of the Chat Completions API is appended to
    /// it — unless the endpoint already carries it, because a person who
    /// wrote the whole path into the file meant it.
    pub fn url(&self) -> String {
        chat_url(&self.profile.endpoint)
    }

    /// **The URL the model's listing comes from.**
    ///
    /// The same base, and the listing's own path.
    pub fn models_url(&self) -> String {
        models_url(&self.profile.endpoint)
    }

    /// **Whether the endpoint may carry the key.**
    ///
    /// The provider's own host, or a loopback address — and a **local**
    /// profile (one that asks for no key) is not restricted at all, because
    /// there is no secret to protect.
    pub fn endpoint_allowed(&self) -> bool {
        self.profile.is_local() || endpoint_is_allowed(&self.profile.endpoint)
    }

    /// The reason the endpoint is refused, when it is.
    pub fn endpoint_refusal(&self) -> Option<String> {
        if self.endpoint_allowed() {
            return None;
        }
        let host = host_of(&self.profile.endpoint).unwrap_or_default();
        Some(format!(
            "a key is sent to the provider's own host ({OPENAI_HOST}) or to a loopback \
             address, and this endpoint names '{host}'"
        ))
    }

    /// The headers the request carries.
    ///
    /// The key is read **now**, for this call, and dropped after it — and it
    /// is read **after** the endpoint is checked, so a refused endpoint never
    /// opens the keychain.
    fn headers(&self) -> Result<Vec<(String, String)>, ProviderError> {
        let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
        if !self.profile.is_local() {
            let secret = self.key.key().ok_or(ProviderError::NoKey)?;
            headers.push((
                "authorization".to_string(),
                format!("Bearer {}", secret.expose()),
            ));
        }
        Ok(headers)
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
        // **before** the key is read.
        if !self.endpoint_allowed() {
            return Err(ProviderError::EndpointRefused {
                endpoint: self.profile.endpoint.clone(),
                reason: self
                    .endpoint_refusal()
                    .unwrap_or_else(|| "the endpoint is not the provider's own".to_string()),
            });
        }

        let headers = self.headers()?;

        let mut messages: Vec<Value> = Vec::new();
        if let Some(system) = &request.system {
            messages.push(json!({ "role": "system", "content": system }));
        }
        // The chat-completions shapes: a string with no image, an array of
        // `text` and `image_url` (a base64 data URL) parts with one.
        let content = if request.images.is_empty() {
            json!(request.prompt)
        } else {
            let mut parts = vec![json!({ "type": "text", "text": request.prompt })];
            for image in &request.images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": format!(
                        "data:{};base64,{}",
                        image.media_type().as_str(),
                        image.base64()
                    ) },
                }));
            }
            json!(parts)
        };
        messages.push(json!({ "role": "user", "content": content }));

        let mut body = serde_json::Map::new();
        body.insert("model".to_string(), json!(self.profile.model));
        body.insert("messages".to_string(), Value::Array(messages));
        body.insert(
            "max_tokens".to_string(),
            json!(request
                .max_tokens
                .or(self.profile.max_tokens)
                .unwrap_or(DEFAULT_MAX_TOKENS)),
        );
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
        if !(200..300).contains(&response.status) {
            let mut body = response.read_to_string().unwrap_or_default();
            body.truncate(400);
            return Err(ProviderError::Status {
                status: response.status,
                body,
            });
        }
        Ok(response)
    }

    /// **The models the endpoint lists.**
    ///
    /// The listing is `GET /v1/models`, and it is the one request that is not
    /// a completion: it is how a person finds out what a local server can
    /// answer with.
    ///
    /// The **order of the rules is the rule** here too: the endpoint is
    /// checked **before** the key is read, so a profile whose endpoint is
    /// another host is refused without the keychain being opened.
    pub fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        if !self.endpoint_allowed() {
            return Err(ProviderError::EndpointRefused {
                endpoint: self.profile.endpoint.clone(),
                reason: self
                    .endpoint_refusal()
                    .unwrap_or_else(|| "the endpoint is not the provider's own".to_string()),
            });
        }
        let headers = self.headers()?;
        let mut response = self
            .client
            .get(&self.models_url(), &headers)
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        if !(200..300).contains(&response.status) {
            let mut body = response.read_to_string().unwrap_or_default();
            body.truncate(400);
            return Err(ProviderError::Status {
                status: response.status,
                body,
            });
        }
        let text = response
            .read_to_string()
            .map_err(|e| ProviderError::Malformed {
                detail: e.to_string(),
            })?;
        let listing: ModelListing =
            serde_json::from_str(&text).map_err(|e| ProviderError::Malformed {
                detail: format!("the listing is not a list of models: {e}"),
            })?;
        Ok(listing.into_models())
    }
}

impl Provider for OpenAiProvider {
    fn name(&self) -> &str {
        "openai"
    }

    fn models(&self) -> Vec<String> {
        // **No model id of the provider's own**: the model is data in the
        // profile file. The **listing** of the endpoint's models is
        // `list_models` — a call, and not a field.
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
        let answer: ChatResponse =
            serde_json::from_str(&text).map_err(|e| ProviderError::Malformed {
                detail: format!("the answer is not a chat completion: {e}"),
            })?;
        Ok(answer.into_completion())
    }

    fn stream(
        &self,
        request: &CompletionRequest,
    ) -> Result<Box<dyn Iterator<Item = Result<Chunk, ProviderError>> + Send>, ProviderError> {
        let response = self.send(request, true)?;
        let reader = response.into_reader();
        Ok(Box::new(ChatStream::new(reader)))
    }
}

/// The URL of the Chat Completions API for an endpoint.
///
/// The endpoint is the profile's own, or the provider's base URL. The path is
/// appended unless the endpoint already carries it.
pub fn chat_url(endpoint: &str) -> String {
    let base = base_of(endpoint);
    if base.ends_with(CHAT_PATH) {
        base
    } else {
        format!("{base}{CHAT_PATH}")
    }
}

/// The URL of the model's listing for an endpoint.
///
/// The same base, and the listing's own path.
pub fn models_url(endpoint: &str) -> String {
    let base = base_of(endpoint);
    if base.ends_with(MODELS_PATH) {
        base
    } else {
        format!("{base}{MODELS_PATH}")
    }
}

/// The base of an endpoint — the profile's own, or the provider's own.
fn base_of(endpoint: &str) -> String {
    if endpoint.trim().is_empty() {
        OPENAI_BASE.to_string()
    } else {
        endpoint.trim().trim_end_matches('/').to_string()
    }
}

/// Whether an endpoint may carry the key.
///
/// The provider's own host, or a **loopback** address. The loopback is the
/// machine this program runs on: the fake endpoint of the tests, and a local
/// server.
pub fn endpoint_is_allowed(endpoint: &str) -> bool {
    let base = if endpoint.trim().is_empty() {
        OPENAI_BASE
    } else {
        endpoint.trim()
    };
    let Some(host) = host_of(base) else {
        return false;
    };
    if host == OPENAI_HOST {
        return true;
    }
    is_loopback(&host)
}

/// The answer of a **non-streamed** call.
///
/// Only the fields this program uses are read, and every one of them has a
/// default: a provider that adds a field does not break the reader, and a
/// provider that leaves one out does not either.
#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    model: String,
    #[serde(default)]
    choices: Vec<ChatChoice>,
    #[serde(default)]
    usage: Option<Usage>,
}

/// One choice of an answer.
#[derive(Debug, Deserialize)]
struct ChatChoice {
    #[serde(default)]
    message: Option<ChatMessage>,
    #[serde(default)]
    finish_reason: Option<String>,
}

/// The message of an answer.
#[derive(Debug, Deserialize)]
struct ChatMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolCallJson>,
}

/// A tool call, as the provider's own schema names it.
#[derive(Debug, Deserialize)]
struct ToolCallJson {
    #[serde(default)]
    id: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    function: Option<FunctionCall>,
}

impl ToolCallJson {
    /// **Whether the call is a function call.**
    ///
    /// The provider's schema says the `type` is always `function` — it is a
    /// constant of the protocol — and a call of another kind is **not** a
    /// function call. A call with **no** `type` is taken as one: a server that
    /// leaves it out meant a function.
    fn is_function(&self) -> bool {
        self.kind.is_empty() || self.kind == "function"
    }
}

/// The function of a tool call.
#[derive(Debug, Deserialize)]
struct FunctionCall {
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: String,
}

/// The token counts of an answer.
#[derive(Debug, Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
}

impl ChatResponse {
    /// The answer, as the program uses it.
    fn into_completion(self) -> Completion {
        let choice = self.choices.first();
        let message = choice.and_then(|c| c.message.as_ref());
        let text = message.and_then(|m| m.content.clone()).unwrap_or_default();
        let tool_calls = message
            .map(|m| {
                m.tool_calls
                    .iter()
                    .filter(|call| call.is_function())
                    .map(tool_call_of)
                    .collect()
            })
            .unwrap_or_default();
        Completion {
            text,
            model: self.model,
            stop_reason: choice.and_then(|c| c.finish_reason.clone()),
            input_tokens: self.usage.as_ref().and_then(|u| u.prompt_tokens),
            output_tokens: self.usage.as_ref().and_then(|u| u.completion_tokens),
            tool_calls,
        }
    }
}

/// The tool call of the provider's own shape, as the program's own.
///
/// Only a **function** call is one: the provider's schema names the type a
/// constant of the protocol, and a call of another kind is not a function
/// call.
fn tool_call_of(call: &ToolCallJson) -> ToolCall {
    let (name, arguments) = match call.function.as_ref() {
        Some(function) => (function.name.clone(), function.arguments.clone()),
        None => (String::new(), String::new()),
    };
    ToolCall {
        id: call.id.clone(),
        name,
        arguments,
    }
}

/// The listing of a server's models.
#[derive(Debug, Deserialize)]
struct ModelListing {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

/// One model of the listing.
#[derive(Debug, Deserialize)]
struct ModelEntry {
    #[serde(default)]
    id: String,
}

impl ModelListing {
    /// The ids of the listing, in the order the server gave them.
    fn into_models(self) -> Vec<String> {
        self.data
            .into_iter()
            .map(|entry| entry.id)
            .filter(|id| !id.trim().is_empty())
            .collect()
    }
}

/// A streamed chunk.
#[derive(Debug, Deserialize)]
struct ChunkResponse {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
}

/// One choice of a streamed chunk.
#[derive(Debug, Deserialize)]
struct ChunkChoice {
    #[serde(default)]
    delta: Option<Delta>,
}

/// The delta of a streamed chunk.
#[derive(Debug, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
}

/// The end of a stream — the literal the provider's own schema names.
const DONE: &str = "[DONE]";

/// The **stream**: the frames, read out of the body, as the pieces of the
/// answer.
///
/// The **decoder** is the `anthropic` provider's own — the server-sent events
/// format is a **format** and not a provider's, so it is written once and
/// borrowed here. What is **this** provider's is the shape of the frame: a
/// chunk of the OpenAI shape, and the `[DONE]` that ends the stream.
struct ChatStream {
    reader: Box<dyn Read + Send>,
    decoder: SseDecoder,
    pending: VecDeque<Result<Chunk, ProviderError>>,
    done: bool,
}

impl ChatStream {
    /// A stream over a body.
    fn new(reader: Box<dyn Read + Send>) -> ChatStream {
        ChatStream {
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
                    // The stream ended. The frames that were cut in half are
                    // dropped: a half-frame is not an answer.
                    self.done = true;
                    for event in self.decoder.finish() {
                        self.push_event(event.data);
                    }
                    return self.pending.pop_front();
                }
                Ok(n) => {
                    for event in self.decoder.push(&buffer[..n]) {
                        self.push_event(event.data);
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

    /// Turns a frame into a piece of the answer — or into nothing.
    fn push_event(&mut self, data: String) {
        let data = data.trim().to_string();
        if data.is_empty() {
            return;
        }
        // The end of the stream is **not** an error and **not** an answer: it
        // is the end.
        if data == DONE {
            self.done = true;
            return;
        }
        let value: Value = match serde_json::from_str(&data) {
            Ok(value) => value,
            Err(e) => {
                self.pending.push_back(Err(ProviderError::MalformedStream {
                    detail: format!("the chunk is not JSON: {e}"),
                }));
                return;
            }
        };
        let chunk: ChunkResponse = match serde_json::from_value(value) {
            Ok(chunk) => chunk,
            Err(e) => {
                self.pending.push_back(Err(ProviderError::MalformedStream {
                    detail: format!("the chunk is not a chat completion chunk: {e}"),
                }));
                return;
            }
        };
        let text = chunk
            .choices
            .first()
            .and_then(|choice| choice.delta.as_ref())
            .and_then(|delta| delta.content.clone());
        if let Some(text) = text {
            self.pending.push_back(Ok(Chunk { text }));
        }
        // A chunk with no text is not an error: it is the **role** of the
        // answer, the **first** piece of it, or a tool call's fragment.
    }
}

impl Iterator for ChatStream {
    type Item = Result<Chunk, ProviderError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_piece()
    }
}
