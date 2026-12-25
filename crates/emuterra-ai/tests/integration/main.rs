// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../action.rs"]
mod action;
#[path = "../anthropic.rs"]
mod anthropic;
#[path = "../audit.rs"]
mod audit;
#[path = "../command_rules.rs"]
mod command_rules;
#[path = "../context.rs"]
mod context;
// Provider tests use different parts of this shared fake endpoint.
#[path = "../agent_permissions.rs"]
mod agent_permissions;
#[allow(
    dead_code,
    reason = "the shared fake endpoint has helpers used by different provider tests"
)]
#[path = "../fake_endpoint.rs"]
mod fake_endpoint;
#[path = "../http.rs"]
mod http;
#[path = "../injection.rs"]
mod injection;
#[path = "../mcp.rs"]
mod mcp;
#[path = "../mcp_listen.rs"]
mod mcp_listen;
#[path = "../mcp_window.rs"]
mod mcp_window;
#[path = "../openai.rs"]
mod openai;
#[path = "../permission.rs"]
mod permission;
#[path = "../profile.rs"]
mod profile;
#[path = "../redact.rs"]
mod redact;
#[path = "../retry_budget.rs"]
mod retry_budget;
#[path = "../vision.rs"]
mod vision;
