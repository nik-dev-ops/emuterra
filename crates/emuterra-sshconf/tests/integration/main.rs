// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../bare_match.rs"]
mod bare_match;
#[path = "../chain_validation.rs"]
mod chain_validation;
#[path = "../command_line.rs"]
mod command_line;
#[path = "../forwards.rs"]
mod forwards;
#[path = "../groups.rs"]
mod groups;
#[path = "../home.rs"]
mod home;
#[path = "../home_source.rs"]
mod home_source;
#[path = "../include_resolve.rs"]
mod include_resolve;
#[path = "../proxy_jump.rs"]
mod proxy_jump;
#[path = "../real_config.rs"]
mod real_config;
#[path = "../strict_mode_spelling.rs"]
mod strict_mode_spelling;
#[path = "../unsupported.rs"]
mod unsupported;
