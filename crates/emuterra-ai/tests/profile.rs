//! The profile file, the settings readers and the crate's own rules — as
//! tests.
//!
//! - the profile file has **one shape** and the model id is **data**;
//! - the eight settings keys read here are read **here first**,
//!   and a key that is absent falls back to the schema's own default;
//! - "**no key = no AI, the application works normally**" — the state is
//!   `Off` with a reason and nothing else changes;
//! - the crate has **no GUI and no SSH** and **no network**.

use std::path::{Path, PathBuf};

use emuterra_ai::{AiSettings, AiState, Profile, ProfileError, ProfileSet, DEFAULT_AI_TOML};
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

/// This crate's own manifest — read by the two rules about it.
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// Writes an `ai.toml` into a temporary directory and hands back its path.
///
/// The directory is temporary in **every** test: a test that wrote into the
/// developer's own configuration directory would be a test that changes the
/// world.
fn write_profile_file(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("ai.toml");
    std::fs::write(&path, text).expect("the profile file");
    (dir, path)
}

/// A file with one profile in it — the shape every profile has.
const ONE_PROFILE: &str = r#"
[[profiles.default]]
provider = "anthropic"
model = "claude-opus-5-5"
api_key_ref = "emuterra.ai.default.anthropic"
max_tokens = 4096
temperature = 0.2
stream = false
context_window = 200000
vision = false
"#;

/// The profile file is **read** — every field of it.
#[test]
fn a_profile_is_read_from_the_file() {
    let (_dir, path) = write_profile_file(ONE_PROFILE);
    let set = ProfileSet::load(&path);

    assert!(set.error().is_none(), "the file parses: {:?}", set.error());
    assert_eq!(set.names(), vec!["default"]);

    let profile = set.get("default").expect("the profile is there");
    assert_eq!(profile.provider, "anthropic");
    assert_eq!(profile.model, "claude-opus-5-5");
    assert_eq!(profile.api_key_ref, "emuterra.ai.default.anthropic");
    assert_eq!(profile.max_tokens, Some(4096));
    assert_eq!(profile.temperature, Some(0.2));
    assert!(!profile.stream);
    assert_eq!(profile.context_window, Some(200000));
    assert!(!profile.vision);
}

/// A file that is **not there** is no profiles — and **not** an error.
///
/// "A key is never asked for if the user does not use AI": a program that
/// treats a missing file as a fault is a program that cannot be started by a
/// person who does not use AI.
#[test]
fn a_missing_file_is_no_profiles() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("there-is-no-ai.toml");

    let set = ProfileSet::load(&path);

    assert!(set.is_empty(), "there are no profiles");
    assert!(set.error().is_none(), "a missing file is not a fault");
    assert!(set.names().is_empty());
}

/// A profile with **no key** is a local profile.
///
/// The rule is the **empty reference** — a server on this machine (Ollama,
/// vLLM, LM Studio, llama.cpp, OpenRouter, Groq, Together) asks for no key,
/// and a profile that names a key is never mistaken for a local one.
#[test]
fn a_profile_without_a_key_is_a_local_profile() {
    let (_dir, path) = write_profile_file(
        r#"
[[profiles.local]]
provider = "openai"
model = "llama3.1:70b"
endpoint = "http://localhost:11434/v1"
api_key_ref = ""
"#,
    );

    let set = ProfileSet::load(&path);
    let profile = set.get("local").expect("the profile is there");

    assert!(profile.api_key_ref.is_empty());
    assert!(profile.is_local(), "an empty reference is a local profile");
    assert_eq!(profile.endpoint, "http://localhost:11434/v1");

    let keyed = Profile {
        provider: "anthropic".into(),
        model: "claude-opus-5-5".into(),
        endpoint: String::new(),
        api_key_ref: "emuterra.ai.default.anthropic".into(),
        max_tokens: None,
        temperature: None,
        stream: true,
        context_window: None,
        vision: false,
    };
    assert!(!keyed.is_local(), "a profile with a reference is not local");
}

/// A name the file does not hold is **refused**, and the refusal **names the
/// profiles it does hold** — a person who typed a name needs to see what the
/// alternatives are.
#[test]
fn an_unknown_profile_is_refused_with_the_names() {
    let (_dir, path) = write_profile_file(
        r#"
[[profiles.default]]
provider = "anthropic"
model = "claude-opus-5-5"

[[profiles.local]]
provider = "openai"
model = "llama3.1:70b"
"#,
    );

    let set = ProfileSet::load(&path);
    let error = set.active("nope").expect_err("the name is not in the file");

    match error {
        ProfileError::Unknown { name, known, .. } => {
            assert_eq!(name, "nope");
            assert_eq!(known, vec!["default".to_string(), "local".to_string()]);
        }
        other => panic!("the refusal names the profile: {other:?}"),
    }
    let sentence = ProfileSet::load(&path)
        .active("nope")
        .expect_err("the name is not in the file")
        .to_string();
    assert!(
        sentence.contains("default") && sentence.contains("local"),
        "the refusal names the profiles it holds: {sentence}"
    );
}

/// A file that does not parse is **refused with the line**.
#[test]
fn a_file_that_does_not_parse_is_refused_with_the_line() {
    let (_dir, path) = write_profile_file(
        r#"
[[profiles.default]]
provider = "anthropic"
model = "unterminated
"#,
    );

    let set = ProfileSet::load(&path);

    match set.error() {
        Some(ProfileError::Parse { line, message, .. }) => {
            assert_eq!(*line, Some(4), "the parser stopped on the model's line");
            assert!(!message.is_empty(), "the refusal says what is wrong");
        }
        other => panic!("the file does not parse: {other:?}"),
    }
    assert!(
        set.is_empty(),
        "a file that does not parse holds no profile"
    );
    assert!(
        set.active("default").is_err(),
        "a broken file is not an empty one"
    );
}

/// A profile that **cannot be called** is refused, and the refusal names the
/// profile and the field.
///
/// A profile names a protocol and a model; without them there is nothing to
/// call, and the refusal belongs where the profile is read — not in the
/// provider's answer, where a person sees an error from somebody else's
/// server.
#[test]
fn a_profile_without_a_model_is_refused_with_the_reason() {
    let (_dir, path) = write_profile_file(
        r#"
[[profiles.default]]
provider = "anthropic"
model = ""
api_key_ref = "emuterra.ai.default.anthropic"
"#,
    );

    let set = ProfileSet::load(&path);

    match set.error() {
        Some(ProfileError::Incomplete { name, field, .. }) => {
            assert_eq!(*name, "default");
            assert_eq!(*field, "model");
        }
        other => panic!("the profile is not usable: {other:?}"),
    }
    assert!(set.is_empty());
    assert!(set.active("default").is_err());
    let sentence = set.error().map(|e| e.to_string()).unwrap_or_default();
    assert!(
        sentence.contains("default") && sentence.contains("model"),
        "the refusal names the profile and the field: {sentence}"
    );
}

/// The **eight settings keys** are read out of the schema — and the schema
/// is the only place a default lives.
#[test]
fn the_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let ai = AiSettings::from_settings(&settings);

    // The defaults are the **schema's** own: read out of the schema here, so
    // a default that changed in the schema and stayed in the code would fail
    // this test.
    assert_eq!(ai.enabled, spec_bool("ai.enabled"));
    assert_eq!(ai.profile, spec_default("ai.profile"));
    assert_eq!(ai.request_timeout_ms, spec_int("ai.request_timeout_ms"));
    assert_eq!(ai.max_retries, spec_int("ai.max_retries"));
    assert_eq!(ai.budget.max_tokens, spec_int("ai.budget.max_tokens"));
    assert_eq!(
        ai.budget.max_calls_per_session,
        spec_int("ai.budget.max_calls_per_session")
    );
    assert_eq!(
        ai.budget.max_cost_per_session_usd,
        spec_default("ai.budget.max_cost_per_session_usd")
            .parse::<f32>()
            .unwrap()
    );

    // And a value that is **not** the default is read as it is written.
    let mut changed = Settings::default();
    changed.set("ai.enabled", "false").unwrap();
    changed.set("ai.profile", "local").unwrap();
    changed.set("ai.request_timeout_ms", "5000").unwrap();
    changed.set("ai.max_retries", "7").unwrap();
    changed.set("ai.budget.max_tokens", "111").unwrap();
    changed
        .set("ai.budget.max_calls_per_session", "12")
        .unwrap();
    changed
        .set("ai.budget.max_cost_per_session_usd", "2.5")
        .unwrap();

    let ai = AiSettings::from_settings(&changed);
    assert!(!ai.enabled);
    assert_eq!(ai.profile, "local");
    assert_eq!(ai.request_timeout_ms, 5000);
    assert_eq!(ai.max_retries, 7);
    assert_eq!(ai.budget.max_tokens, 111);
    assert_eq!(ai.budget.max_calls_per_session, 12);
    assert_eq!(ai.budget.max_cost_per_session_usd, 2.5);
}

/// The **timeout of one call** is the schema's number, and it is never zero.
///
/// It is the number `UreqClient::new` takes — the seam holds no copy of a
/// default, and a timeout of zero is not a timeout: a client that gives up
/// before it starts is a client that never calls.
#[test]
fn the_timeout_of_one_call_is_the_schema_s_number() {
    let settings = Settings::default();
    let ai = AiSettings::from_settings(&settings);
    assert_eq!(
        ai.request_timeout(),
        spec_int("ai.request_timeout_ms").max(1) as u64,
        "the timeout is not the schema's own number"
    );

    let mut changed = Settings::default();
    changed.set("ai.request_timeout_ms", "5000").unwrap();
    assert_eq!(AiSettings::from_settings(&changed).request_timeout(), 5000);
}

/// A profile the settings' enum does **not** name is **ignored with a note**.
///
/// It is not an error: a file with a profile the settings do not select is a
/// normal thing to have.
#[test]
fn a_profile_the_enum_does_not_name_is_ignored_with_a_note() {
    let (_dir, path) = write_profile_file(
        r#"
[[profiles.default]]
provider = "anthropic"
model = "claude-opus-5-5"

[[profiles.my-own]]
provider = "openai"
model = "llama3.1:70b"
"#,
    );

    let set = ProfileSet::load(&path);

    assert!(
        !set.names().contains(&"my-own"),
        "the profile the enum does not name is not selectable: {:?}",
        set.names()
    );
    let notes = set.notes();
    assert_eq!(notes.len(), 1, "one note for the one ignored profile");
    assert!(
        notes[0].contains("my-own") && notes[0].contains("ai.profile"),
        "the note names the profile and the setting: {}",
        notes[0]
    );
    assert!(
        set.active("my-own").is_err(),
        "an ignored profile cannot be selected"
    );
    assert!(
        set.active("default").is_ok(),
        "the profile the enum names is still there"
    );
}

/// **No key does not stop the program**.
///
/// There is no profile file and no key: the state is `Off` **with a reason**,
/// the settings are still read, and nothing else changes. A program that
/// cannot be started by a person who does not use AI is a program with a
/// fault in it.
#[test]
fn no_key_does_not_stop_the_program() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("there-is-no-ai.toml");
    let settings = Settings::default();

    let state = AiState::load(&settings, &path);

    match &state {
        AiState::Off { reason } => {
            assert!(!reason.is_empty(), "the reason says why: {reason}");
            assert!(
                reason.contains("ai.toml") || reason.contains("profile"),
                "the reason names the profile file: {reason}"
            );
        }
        AiState::Ready { .. } => panic!("there is no profile and no key: {state:?}"),
    }
    assert!(!state.is_ready());
    assert!(state.reason().is_some());

    // **Nothing else changes**: the settings are still read out of the
    // schema, and the budget is still the schema's.
    let ai = AiSettings::from_settings(&settings);
    assert_eq!(ai.budget.max_tokens, spec_int("ai.budget.max_tokens"));
    assert_eq!(ai.request_timeout_ms, spec_int("ai.request_timeout_ms"));

    // And the switch off is its own reason — a person who turned the AI off
    // gets that answer and not the file's.
    let mut off = Settings::default();
    off.set("ai.enabled", "false").unwrap();
    let state = AiState::load(&off, &path);
    assert!(state.reason().unwrap().contains("ai.enabled"));
}

/// **The default profile names Claude Opus 5 — and the code holds no model
/// id**.
///
/// The model id lives in the **file**, so a new model is an edit and not a
/// release. The template is outside `src/` for that reason, and the grep
/// below says so.
#[test]
fn the_default_profile_names_claude_opus_5_5() {
    assert!(
        DEFAULT_AI_TOML.contains("claude-opus-5-5"),
        "the template names the model"
    );
    assert!(
        DEFAULT_AI_TOML.contains("[[profiles.default]]"),
        "the template has the one shape"
    );

    // The template and the reader agree: the file the program writes is a
    // file the program can read.
    let (_dir, path) = write_profile_file(DEFAULT_AI_TOML);
    let set = ProfileSet::load(&path);
    assert!(
        set.error().is_none(),
        "the template parses: {:?}",
        set.error()
    );
    assert_eq!(set.names(), vec!["default"]);
    let profile = set.get("default").expect("the profile is there");
    assert_eq!(profile.provider, "anthropic");
    assert_eq!(profile.model, "claude-opus-5-5");
    assert_eq!(profile.api_key_ref, "emuterra.ai.default.anthropic");
    assert!(
        DEFAULT_AI_TOML.contains("claude-sonnet-5-5"),
        "the template names the cheaper model in a comment"
    );

    // **The code holds no model id.**
    let mut found = Vec::new();
    for path in rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
        let text = std::fs::read_to_string(&path).expect("the source");
        if text.contains("claude-") {
            found.push(path.display().to_string());
        }
    }
    assert!(
        found.is_empty(),
        "the model id is data, in the file: these sources name one: {found:?}"
    );
}

/// The crate has **no GUI and no SSH**.
///
/// The check reads the **real manifest**, and it is proved able to fail: a
/// dirty manifest is read first, so a check that cannot see a dependency
/// cannot pass by accident.
#[test]
fn the_ai_crate_has_no_gui_and_no_ssh() {
    let dirty = "[dependencies]\nwgpu = \"26\"\n";
    assert!(
        dependency_names(dirty).iter().any(|name| name == "wgpu"),
        "the check has to see a dependency in text that contains one"
    );

    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    let names = dependency_names(&manifest);
    let forbidden: Vec<&String> = names
        .iter()
        .filter(|name| FORBIDDEN.contains(&name.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "the AI crate has no GUI and no SSH: it may not depend on {FORBIDDEN:?}, and \
         `Cargo.toml` names {forbidden:?}"
    );
}

/// The manifest does **not** claim that no package enters the lock.
///
/// A comment that says the opposite of what is true is a defect in a file the
/// reader trusts, and the claim is checked on the **code** (the manifest's own
/// comments) and not on the prose that explains it.
#[test]
fn the_manifest_does_not_claim_that_no_package_enters_the_lock() {
    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    for row in manifest.lines() {
        let comment = row.trim();
        if !comment.starts_with('#') {
            continue;
        }
        let claim = comment.trim_start_matches('#').trim();
        assert!(
            !claim.starts_with("**No package enters `Cargo.lock`"),
            "the manifest claims that no package enters the lock, and the HTTP edge added \
             fifty-two entries to it: {claim}"
        );
    }
}

/// The packages the crate may not depend on.
const FORBIDDEN: &[&str] = &[
    "wgpu",
    "winit",
    "russh",
    "emuterra-ui",
    "emuterra-core",
    "emuterra-termcore",
    "emuterra-sshcore",
    "emuterra-sshfs",
];

/// The manifest declares **every** internal dependency the crate will need,
/// so that only the HTTP client touches the manifest again.
#[test]
fn the_manifest_declares_every_dependency_the_crate_will_need() {
    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    let names = dependency_names(&manifest);
    for wanted in [
        "emuterra-session",
        "emuterra-secrets",
        "emuterra-ipc",
        "serde",
        "serde_json",
        "toml",
    ] {
        assert!(
            names.iter().any(|name| name == wanted),
            "the manifest declares {wanted}: {names:?}"
        );
    }
}

/// The names of the packages a manifest declares, **comments left out**.
///
/// A check that cannot tell a comment from a dependency sends the author to
/// delete the reason a rule was made — so the comment lines are skipped and
/// only the dependency lines are read.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        if section == "dependencies" || section.starts_with("dependencies.") {
            let key = trimmed.split('=').next().unwrap_or(trimmed).trim();
            if !key.is_empty() {
                found.push(key.trim_matches('"').to_string());
            }
        }
    }
    found
}

/// Every `.rs` file under a directory.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(rust_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            found.push(path);
        }
    }
    found
}

/// The schema's own default of a key, as a string.
fn spec_default(key: &str) -> String {
    defaults::spec_for(key)
        .unwrap_or_else(|| panic!("the schema has the key {key}"))
        .default
        .to_string()
}

/// The schema's own default of a **boolean** key.
fn spec_bool(key: &str) -> bool {
    spec_default(key).parse().unwrap_or_else(|_| {
        panic!(
            "the schema's default of {key} is a boolean: {}",
            spec_default(key)
        )
    })
}

/// The schema's own default of an **integer** key.
fn spec_int(key: &str) -> i64 {
    spec_default(key).parse().unwrap_or_else(|_| {
        panic!(
            "the schema's default of {key} is an integer: {}",
            spec_default(key)
        )
    })
}
