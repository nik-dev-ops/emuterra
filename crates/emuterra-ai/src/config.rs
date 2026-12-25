//! The **settings** of the AI, read out of the schema — and the state the
//! program is in because of them.
//!
//! Every number here comes from `settings.toml` and from nowhere else: a key
//! that is absent falls back to the **schema's own** default, so this module
//! holds no second copy of a default that could drift away from the schema's.
//!
//! The other `ai.*` keys are read elsewhere.

use std::path::Path;

use emuterra_session::settings::Settings;

use crate::profile::{Profile, ProfileSet};

/// The **limits** of one session's budget — the three `ai.budget.*` keys as
/// one struct.
///
/// **These are the limits and not the account.** Two types with the same
/// name would be two answers to "what is the budget?", so the limits are
/// `BudgetLimits` and the account is `Budget`.
///
/// Exceeding any of the three ends the action with the sentence "AI budget
/// exceeded" — and that sentence is the **account's** to give.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BudgetLimits {
    /// `ai.budget.max_tokens` — the tokens of one session.
    pub max_tokens: i64,
    /// `ai.budget.max_calls_per_session` — the calls of one session.
    pub max_calls_per_session: i64,
    /// `ai.budget.max_cost_per_session_usd` — the cost of one session, in US
    /// dollars. Only meaningful for a profile with a price.
    pub max_cost_per_session_usd: f32,
}

/// The settings of the AI, as the program reads them.
#[derive(Debug, Clone, PartialEq)]
pub struct AiSettings {
    /// `ai.enabled` — whether the assistant is in use at all.
    pub enabled: bool,
    /// `ai.profile` — the name of the profile in force.
    pub profile: String,
    /// `ai.request_timeout_ms` — the timeout of one call.
    pub request_timeout_ms: i64,
    /// `ai.max_retries` — the repetitions of a 429 or a 5xx.
    pub max_retries: i64,
    /// `ai.audit` — whether the decisions are written to the audit log.
    pub audit: bool,
    /// The three budget keys, as one set of **limits**.
    pub budget: BudgetLimits,
}

impl AiSettings {
    /// **Reads the nine keys out of the settings.**
    ///
    /// A key that is absent falls back to the schema's own default
    /// (`Settings::int_or_default` and friends), so this module holds no
    /// copy of a default.
    pub fn from_settings(settings: &Settings) -> AiSettings {
        AiSettings {
            enabled: settings.bool_or_default("ai.enabled"),
            profile: settings.str_or_default("ai.profile").to_string(),
            request_timeout_ms: settings.int_or_default("ai.request_timeout_ms"),
            max_retries: settings.int_or_default("ai.max_retries"),
            audit: settings.bool_or_default("ai.audit"),
            budget: BudgetLimits {
                max_tokens: settings.int_or_default("ai.budget.max_tokens"),
                max_calls_per_session: settings.int_or_default("ai.budget.max_calls_per_session"),
                max_cost_per_session_usd: settings
                    .num_or_default("ai.budget.max_cost_per_session_usd"),
            },
        }
    }

    /// **The timeout of one call, in milliseconds** — the number
    /// [`crate::http::UreqClient::new`] takes.
    ///
    /// It is the schema's `ai.request_timeout_ms` and nothing else, and it is
    /// **at least one millisecond**: a timeout of zero is not a timeout, and a
    /// client that gives up before it starts is a client that never calls.
    pub fn request_timeout(&self) -> u64 {
        self.request_timeout_ms.max(1) as u64
    }
}

/// **What the program is doing about the AI.**
///
/// "**No key = no AI, the application works normally.**" So there are exactly
/// two answers — the AI is in use, or it is not, and the reason says why.
/// Nothing else in the program changes.
#[derive(Debug, Clone, PartialEq)]
pub enum AiState {
    /// The AI is **not** in use. The reason is for a person.
    Off { reason: String },
    /// The AI is in use: the settings and the profile in force.
    Ready {
        settings: AiSettings,
        profile: Profile,
    },
}

impl AiState {
    /// **Reads the profile file and decides.**
    ///
    /// The file is `path` — `Paths::ai_file()` in the program, a temporary
    /// directory in the tests.
    pub fn load(settings: &Settings, path: &Path) -> AiState {
        let settings = AiSettings::from_settings(settings);
        let profiles = ProfileSet::load(path);
        AiState::resolve(&settings, &profiles)
    }

    /// **The decision**, over a settings and a profile set that are already in
    /// hand.
    ///
    /// The order of the rules is the rule: the switch first (a person who
    /// turned the AI off gets no AI whatever the file says), then the file's
    /// own fault, then the profile in force.
    pub fn resolve(settings: &AiSettings, profiles: &ProfileSet) -> AiState {
        if !settings.enabled {
            return AiState::Off {
                reason: "the AI is turned off (ai.enabled = false)".to_string(),
            };
        }
        if let Some(error) = profiles.error() {
            return AiState::Off {
                reason: error.to_string(),
            };
        }
        if profiles.is_empty() {
            let where_ = match profiles.path() {
                Some(path) => format!(" (the profile file is {})", path.display()),
                None => String::new(),
            };
            return AiState::Off {
                reason: format!("there is no AI profile{where_}"),
            };
        }
        match profiles.active(&settings.profile) {
            Ok(profile) => AiState::Ready {
                settings: settings.clone(),
                profile: profile.clone(),
            },
            Err(error) => AiState::Off {
                reason: error.to_string(),
            },
        }
    }

    /// Whether the AI is in use.
    pub fn is_ready(&self) -> bool {
        matches!(self, AiState::Ready { .. })
    }

    /// The reason the AI is **not** in use, when it is not.
    pub fn reason(&self) -> Option<&str> {
        match self {
            AiState::Off { reason } => Some(reason),
            AiState::Ready { .. } => None,
        }
    }
}
