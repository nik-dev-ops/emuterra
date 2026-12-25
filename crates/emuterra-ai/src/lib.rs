//! The **AI layer** of Emuterra.
//!
//! The crate has **no GUI and no SSH**: it depends on `emuterra-session` (the
//! settings schema and the paths), `emuterra-secrets` (the key in the
//! keychain) and `emuterra-ipc` (the window bridge), and on nothing else of
//! ours. It does **not** depend on `emuterra-termcore` (the context is *text*
//! handed to it, so the crate never reads a grid), on `emuterra-ui` and on
//! `emuterra-core` (the SSH stack): every operation that needs a live session
//! is answered by **the window**, over the IPC protocol.
//!
//! *Why it matters:* a crate that depends on `russh` cannot be tested without
//! a host, and a crate that depends on `wgpu` cannot be tested without a
//! display — and the AI's own rules (the redaction, the budget, the
//! permission) are the rules most worth testing in isolation. The rule is
//! checked on the real manifest by
//! `crates/emuterra-ai/tests/profile.rs::the_ai_crate_has_no_gui_and_no_ssh`.
//!
//! ## What is here today
//!
//! - [`profile`] — the profile file `ai.toml`, its one shape and the profile
//!   set it holds;
//! - [`config`] — the eight settings keys this crate reads,
//!   and the state the program is in because of them ("no key = no AI, the
//!   application works normally");
//! - [`context`] — the **context** that goes to the model, built by a pure
//!   function and labelled as data;
//! - [`prompt`] — the **prompt** itself: the system half, the user half and
//!   the action that made them;
//! - [`retry`] — the **retry policy** of one call: the backoff, the statuses
//!   that are retried, the `Retry-After` the server asked for and the
//!   timeout of one attempt;
//! - [`budget`] — the **account** of one session's spending and the refusal
//!   when the next call would pass a limit;
//! - [`template`] — the `ai.toml` a person is given, with the model id
//!   **as data**;
//! - [`keyref`] — the **reference** to a key in the credential store
//!   (`<service>.<user>`), split at the longest service the program knows;
//! - [`secret`] — the AI's own **namespace** in the credential store, and the
//!   store's access for it;
//! - [`http`] — the **HTTP seam**: the trait the network is behind, so a test
//!   answers without a socket;
//! - [`provider`] — the provider trait, the **`anthropic`** provider and the
//!   **`openai`** one (the Chat Completions API, which is also what a local
//!   server speaks), each with the wire details recorded from the provider's
//!   own documentation.
//! - [`redact`] — the **redaction**: the credentials masked before anything
//!   leaves the machine, and the switch `ai.redact` that turns it off.
//! - [`audit`] — the **audit log**: an append-only JSONL file that holds
//!   **the decision and not the content**.
//! - [`mcp`] — the **MCP server**: JSON-RPC 2.0 over stdio, the thirteen
//!   tools and the three resources as a registry of data, and the permission
//!   gate in front of every call; [`mcp::window`] is the **bridge to the
//!   running window** over `emuterra-ipc` — the session tools and the
//!   confirmation, and "no window is running" when nobody answers.

#![forbid(unsafe_code)]

pub mod action;
pub mod audit;
pub mod budget;
pub mod command_rules;
pub mod config;
pub mod context;
pub mod http;
pub mod injection;
pub mod keyref;
pub mod mcp;
pub mod permission;
pub mod profile;
pub mod prompt;
pub mod provider;
pub mod redact;
pub mod retry;
pub mod secret;
pub mod template;
pub mod vision;

pub use action::{Action, Suggestion, ALL, CHANGES_SYSTEM_NOTE, DANGEROUS_WORDS};
// The audit log's decision vocabulary is `AuditDecision` at the root: the
// retry policy has a `Decision` of its own, and two types with one name would
// be two answers to "what was decided?". The module keeps its own name.
pub use audit::{AuditError, AuditListing, AuditRecord, AuditWriter, Decision as AuditDecision};
pub use budget::{Budget, BudgetExceeded};
pub use config::{AiSettings, AiState, BudgetLimits};
pub use context::{Context, ContextLimits, ContextPart, PartKind, DATA_NOTICE};
pub use http::{HttpClient, HttpError, HttpRequest, HttpResponse, UreqClient};
// The injection defence's types are named apart from the rest: a `Verdict` is
// the gate's answer, a `RecordState` says whether the decision was written,
// and `Boundary` and `ModelRequest` are the two things the rest of the
// program hands to the guard. Its **`Call`** stays in its module — the MCP
// server's registry has a `Call` of its own (`mcp::tools::Call`), and one
// name for two collaborators is one name for no answer.
pub use injection::{
    escape_markers, is_inside, Boundary, Executor, InjectionGuard, ModelRequest, RecordState,
    Shown, Verdict, BOUNDARY_BEGIN, BOUNDARY_END, DATA_RULE,
};
pub use keyref::KeyRef;
// The MCP server's own names stay in their module: the registry's `Tool`
// would be a second `Tool` next to the permission model's, and the MCP
// server's `Bridge` is a window's word and not a permission model's.
pub use mcp::{Clock, McpServer, SystemClock, TRANSPORT_STDIO};
// The permission model's decision is `PermissionDecision` at the root: the
// retry policy and the audit log each have a `Decision` of their own, and one
// name for three answers is no name at all. The module keeps its own name.
pub use permission::{
    AskAnswer, AskRequest, Asker, Decision as PermissionDecision, Permission, PermissionSettings,
    Tool, ToolClass, AUTO_SAFE_CLASSES, AUTO_WARNING, NO_ONE_TO_ASK, TOOL_CLASSES,
};
pub use profile::{Profile, ProfileError, ProfileSet};
pub use prompt::Prompt;
pub use provider::{
    Chunk, Completion, CompletionRequest, KeySource, NoKey, OpenAiProvider, Provider,
    ProviderError, ToolCall,
};
pub use redact::{redact, Redactor};
pub use retry::{is_retryable_status, Decision, RetryPolicy, Timeout};
pub use secret::{AiStore, SERVICE_AI};
pub use template::DEFAULT_AI_TOML;
pub use vision::{
    encode_base64, read_image, ImageBlock, MediaType, VisionError, VisionLimits, VisionRequest,
};
