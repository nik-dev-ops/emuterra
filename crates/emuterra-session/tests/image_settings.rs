//! The design's `[images]` block, key by key.
//!
//! The test is the transcription of that code block, one assertion per line of
//! it — if the plan and the schema ever disagree, one of them is wrong and
//! this names which.

use emuterra_session::defaults::Kind;
use emuterra_session::defaults::SPECS;
use emuterra_session::Settings;

/// Every key of the design's block, with the default the plan writes next to
/// it.
///
/// Both blocks are the same; if one of them is edited and the other is not,
/// this table is the place the difference shows up.
const PLAN: &[(&str, &str)] = &[
    ("images.enabled", "true"),
    ("images.protocols", r#"["kitty", "iterm2"]"#),
    ("images.max_width_cols", "200"),
    ("images.max_decode_bytes", "16777216"),
    ("images.max_concurrent", "64"),
    ("images.max_memory_mb", "256"),
    ("images.remote_enabled", "true"),
    ("images.placeholder", "image"),
    ("images.actions", "click"),
];

/// The default value of a key, parsed the way its kind makes it parseable.
///
/// The plan writes `enabled = true` and `placeholder = image`; neither is
/// parseable as TOML on its own (`image` is not a float), so a bare
/// `want.parse()` is wrong for a string key and right for a switch. The kind
/// decides, and the kind is one of four.
fn as_toml(spec: &emuterra_session::defaults::Spec, text: &str) -> toml::Value {
    match spec.kind {
        Kind::Bool => toml::Value::Boolean(text.trim() == "true"),
        Kind::Int => toml::Value::Integer(
            text.trim()
                .parse()
                .unwrap_or_else(|e| panic!("{} = {text} is not an integer: {e}", spec.key)),
        ),
        Kind::StrList => text
            .parse()
            .unwrap_or_else(|e| panic!("{} = {text} is not a list: {e}", spec.key)),
        Kind::Str | Kind::Float => toml::Value::String(text.to_string()),
    }
}

#[test]
fn every_key_of_the_block_exists_with_its_default() {
    let s = Settings::default();
    for (key, want) in PLAN {
        let spec = SPECS
            .iter()
            .find(|sp| sp.key == *key)
            .unwrap_or_else(|| panic!("{key} is not in the schema"));
        // **The schema's own text**, so a default that is right in the settings
        // and wrong in the schema is caught too.
        assert_eq!(
            spec.default.trim(),
            *want,
            "{key}: the schema's default is not the expected text"
        );
        assert_eq!(
            s.get(key).unwrap(),
            &as_toml(spec, want),
            "{key}: the settings do not carry the default the plan writes"
        );
    }
}

#[test]
fn the_block_has_exactly_those_nine_keys() {
    let keys: Vec<&str> = SPECS
        .iter()
        .map(|sp| sp.key)
        .filter(|k| k.starts_with("images."))
        .collect();
    assert_eq!(
        keys.len(),
        PLAN.len(),
        "the schema has {} images keys and the plan has {}: {keys:?}",
        keys.len(),
        PLAN.len()
    );
}

#[test]
fn the_kinds_are_the_ones_the_limits_need() {
    // A limit that cannot be written is not a limit. Each key's kind is the one
    // the value has: `true` is a switch, `16777216` is a number,
    // `["kitty", "iterm2"]` is a list, `click` is one of two named choices.
    for key in ["images.enabled", "images.remote_enabled"] {
        assert_eq!(
            SPECS.iter().find(|sp| sp.key == key).unwrap().kind,
            Kind::Bool,
            "{key} is written as a switch in the plan"
        );
    }
    for key in [
        "images.max_width_cols",
        "images.max_decode_bytes",
        "images.max_concurrent",
        "images.max_memory_mb",
    ] {
        assert_eq!(
            SPECS.iter().find(|sp| sp.key == key).unwrap().kind,
            Kind::Int,
            "{key} is written as a number in the plan"
        );
    }
    assert_eq!(
        SPECS
            .iter()
            .find(|sp| sp.key == "images.protocols")
            .unwrap()
            .kind,
        Kind::StrList
    );
    assert_eq!(
        SPECS
            .iter()
            .find(|sp| sp.key == "images.placeholder")
            .unwrap()
            .kind,
        Kind::Str,
        "the value is the text shown when the format is \
         unsupported, so it is free text. It was an enum of image|block|hidden, \
         which no user could put their own word into."
    );
    assert_eq!(
        SPECS
            .iter()
            .find(|sp| sp.key == "images.placeholder")
            .unwrap()
            .allowed,
        None
    );
    let actions = SPECS.iter().find(|sp| sp.key == "images.actions").unwrap();
    assert_eq!(actions.kind, Kind::Str);
    assert_eq!(
        actions.allowed,
        Some(&["click", "none"][..]),
        "there are two choices: click | none"
    );
}

#[test]
fn the_placeholder_can_hold_the_users_own_words() {
    // The consequence of the previous test: an enum could only ever say "image",
    // "block" or "hidden". A user whose images are refused needs to say **what**
    // is wrong.
    let mut s = Settings::default();
    s.set("images.placeholder", "[image: disabled by settings]")
        .unwrap();
    assert_eq!(
        s.get_str("images.placeholder"),
        Some("[image: disabled by settings]")
    );
    let spec = SPECS
        .iter()
        .find(|sp| sp.key == "images.placeholder")
        .unwrap();
    assert!(spec.allowed.is_none(), "the value is still constrained");
}

#[test]
fn a_limit_rejects_a_value_that_would_remove_it() {
    // The schema's contract for a number outside its range is **clamp and
    // warn**, not reject — `Settings::set` says so in its own output. What has
    // to be true is that the value the user wrote does not become the value in
    // force: `max_concurrent = 0` means "no image may ever be alive", which is
    // not what anyone means by a limit. `max_width_cols = 0` the plan **does**
    // define ("0 = no limit"), so its minimum is 0 and the write stands.
    let mut s = Settings::default();
    s.set("images.max_concurrent", "0").unwrap();
    assert_eq!(
        s.get_int("images.max_concurrent"),
        Some(1),
        "0 alive images must not become the value in force"
    );
    s.set("images.max_width_cols", "0").unwrap();
    assert_eq!(
        s.get_int("images.max_width_cols"),
        Some(0),
        "0 means 'no limit' for this key, so it must be writable"
    );
}

#[test]
fn remote_enabled_is_the_security_switch_and_it_round_trips() {
    // The value a user writes has to survive a write and a read back through a
    // real file, or the switch is decoration.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    Settings::update(&path, "images.remote_enabled", "false").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("remote_enabled = false"),
        "the switch was not written: {text}"
    );
    assert_eq!(
        Settings::load(&path)
            .unwrap()
            .get_bool("images.remote_enabled"),
        Some(false),
        "the switch was written and did not come back"
    );
}
