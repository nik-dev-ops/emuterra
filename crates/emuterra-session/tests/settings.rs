use emuterra_session::defaults::{Kind, SPECS};
use emuterra_session::{check_value, ConfigError, Settings, ValueOutcome};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn write_cfg(dir: &tempfile::TempDir, body: &str) -> PathBuf {
    let p = dir.path().join("settings.toml");
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(body.as_bytes()).unwrap();
    p
}

/// Whether a diagnostic **names** `path`.
///
/// `display_path` renders a path inside the user's home as `~/...`, because that is
/// shorter and the user recognises it. So a message may legitimately carry the
/// abbreviated form — and on Windows it always does, because `tempfile::tempdir()`
/// is `~/AppData/Local/Temp/...`, which is **inside** `$HOME`, while on Linux `/tmp`
/// is outside it.
///
/// An assertion that demands the full path is therefore a statement about the
/// **platform**, not about the code: it failed 13 tests on a real Windows machine,
/// with messages that did name the file. The intent — *the message names the file,
/// and is not only `~`* — is kept. The test that guards the full-path contract
/// (`…outside_home_stays_full`) is untouched, because it uses a path that really is
/// outside home.
fn names(msg: &str, path: &std::path::Path) -> bool {
    msg.contains(path.to_string_lossy().as_ref())
        || msg.contains(&emuterra_session::display_path(path))
}
#[test]
fn missing_file_yields_defaults() {
    let d = tmp();
    let s = Settings::load(&d.path().join("missing.toml")).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(4)
    );
    assert!(s.warnings().is_empty());
}

#[test]
fn section_shorthand_is_expanded_to_dotted_key() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nmax_files = 12\n");
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(12)
    );
}

#[test]
fn unknown_key_is_warned_but_file_still_loads() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nmax_files = 8\nunknown_key = 1\n");
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(8)
    );
    assert!(s.warnings().iter().any(|w| w.contains("unknown_key")));
}

#[test]
fn retired_settings_are_removed_by_the_versioned_migration() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "schema = 2\n[keyboard]\nkey_protocol = \"kitty\"\n[terminal]\nalt_screen_mode = \"separate\"\nfont_smoothing = false\n[ui]\nicon_set = \"custom\"\nonboarding_done = true\nkeep = \"yes\"\n[profiles.wan.keyboard]\nkey_protocol = \"kitty\"\n[profiles.wan.terminal]\nalt_screen_mode = \"separate\"\nfont_smoothing = false\n[profiles.wan.ui]\nicon_set = \"custom\"\nonboarding_done = true\nkeep = \"profile\"\n",
    );
    let loaded = Settings::load(&p).expect("the old settings schema migrates");
    assert_eq!(loaded.schema, 3);
    for key in [
        "keyboard.key_protocol",
        "terminal.alt_screen_mode",
        "terminal.font_smoothing",
        "ui.icon_set",
        "ui.onboarding_done",
    ] {
        assert!(loaded.get(key).is_none(), "{key} was retired");
    }
    assert_eq!(
        loaded.profile("wan").unwrap()["ui.keep"].as_str(),
        Some("profile")
    );
    Settings::update(&p, "transfer.max_files", "8").expect("the migrated image can be saved");
    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(doc["schema"].as_integer(), Some(3));
    assert_eq!(doc["ui"]["keep"].as_str(), Some("yes"));
    assert_eq!(
        doc["profiles"]["wan"]["ui"]["keep"].as_str(),
        Some("profile")
    );
    for (table, key) in [
        ("keyboard", "key_protocol"),
        ("terminal", "alt_screen_mode"),
        ("terminal", "font_smoothing"),
        ("ui", "icon_set"),
        ("ui", "onboarding_done"),
    ] {
        assert!(
            doc.get(table)
                .and_then(toml::Value::as_table)
                .is_none_or(|values| !values.contains_key(key)),
            "{table}.{key} is retired"
        );
        assert!(doc
            .get("profiles")
            .and_then(toml::Value::as_table)
            .and_then(|profiles| profiles.get("wan"))
            .and_then(toml::Value::as_table)
            .and_then(|profile| profile.get(table))
            .and_then(toml::Value::as_table)
            .is_none_or(|values| !values.contains_key(key)));
    }
}

#[test]
fn out_of_range_is_clamped_and_reported() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nmax_files = 9999\n");
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(64)
    );
}

#[test]
fn bad_type_is_reported_with_file_and_line() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "schema = 1\n\n[terminal]\nscrollback_lines = \"not-an-integer\"\nosc52_max_bytes = 2048\n",
    );
    let s = Settings::load(&p).unwrap();
    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("scrollback_lines"))
        .expect("the type warning");
    assert!(
        w.contains("int"),
        "the message names the expected type: {w}"
    );
    assert!(
        w.contains("settings.toml"),
        "the message contains the file: {w}"
    );
    assert!(
        w.contains(":4:"),
        "the message has the value's real line: {w}"
    );
    assert_eq!(s.int_or_default("terminal.scrollback_lines"), 50_000);
    assert_eq!(s.int_or_default("terminal.osc52_max_bytes"), 2048);
}

#[test]
fn wrong_type_for_password_saving_reports_line_without_exposing_value() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "schema = 1\n\n[ssh]\nsave_passwords = \"not-a-boolean\"\n",
    );

    let settings = Settings::load(&p).expect("wrong type is recoverable");
    let warning = settings
        .warnings()
        .iter()
        .find(|warning| warning.contains("ssh.save_passwords"))
        .expect("password-saving setting warning");

    assert!(
        warning.contains("settings.toml:4:"),
        "exact source line: {warning}"
    );
    assert!(warning.contains("must be bool"), "expected type: {warning}");
    assert!(
        !warning.contains("not-a-boolean"),
        "the invalid value is not disclosed: {warning}"
    );
    assert_eq!(
        settings.bool_or_default("ssh.save_passwords"),
        Settings::default().bool_or_default("ssh.save_passwords"),
        "the authoritative default remains in effect"
    );
}

#[test]
fn wrong_type_source_line_survives_complex_valid_toml_neighbors() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "# Unicode prefix λ\n\
         extension = { at = 1979-05-27T07:32:00Z, rate = 1.25, enabled = true }\n\
         multiline = \"\"\"text containing terminal.scrollback_lines = decoy\n\
         and another line\n\
         \"\"\"\n\
         [[extensions.entries]]\n\
         name = \"web-1\"\n\
         enabled = false\n\
         [terminal]\n\
         neighbour = { nested = [1, { okay = true }] }\n\
         osc52_max_bytes = 3072\n\
         scrollback_lines = \"wrong-type\"\n",
    );
    let s = Settings::load(&p).expect("valid neighboring TOML remains loadable");
    let warning = s
        .warnings()
        .iter()
        .find(|warning| warning.contains("terminal.scrollback_lines"))
        .expect("wrong type is still reported");
    assert!(
        warning.contains(":12:"),
        "the parser span maps to the real line: {warning}"
    );
    assert_eq!(s.int_or_default("terminal.scrollback_lines"), 50_000);
    assert_eq!(s.int_or_default("terminal.osc52_max_bytes"), 3072);
}

#[test]
fn source_lines_distinguish_literal_dotted_keys_from_nested_tables() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "\"terminal.scrollback_lines\" = \"wrong-root-key\"\n\
         [terminal]\n\
         scrollback_lines = \"wrong-table-key\"\n",
    );
    let s = Settings::load(&p).expect("both distinct TOML paths remain readable");
    let warnings: Vec<&str> = s
        .warnings()
        .iter()
        .filter(|warning| warning.contains("terminal.scrollback_lines"))
        .map(String::as_str)
        .collect();
    assert_eq!(
        warnings.len(),
        2,
        "both canonical collisions are reported: {warnings:?}"
    );
    assert!(
        warnings.iter().any(|warning| warning.contains(":1:")),
        "literal dotted key line is preserved: {warnings:?}"
    );
    assert!(
        warnings.iter().any(|warning| warning.contains(":3:")),
        "nested table key line is preserved: {warnings:?}"
    );
    assert_eq!(s.int_or_default("terminal.scrollback_lines"), 50_000);
}

#[test]
fn source_lines_pin_the_invalid_member_of_a_canonical_key_collision() {
    let first_dir = tmp();
    let first_path = write_cfg(
        &first_dir,
        "\"terminal.scrollback_lines\" = \"wrong-root-key\"\n\
         [terminal]\nscrollback_lines = 123\n",
    );
    let first = Settings::load(&first_path).expect("the colliding TOML paths are valid");
    let first_warning = first
        .warnings()
        .iter()
        .find(|warning| warning.contains("terminal.scrollback_lines"))
        .expect("the root-key type warning");
    assert!(
        first_warning.contains("settings.toml:1:"),
        "the invalid literal dotted key keeps its own line: {first_warning}"
    );
    assert_eq!(first.int_or_default("terminal.scrollback_lines"), 123);

    let second_dir = tmp();
    let second_path = write_cfg(
        &second_dir,
        "\"terminal.scrollback_lines\" = 123\n\
         [terminal]\nscrollback_lines = \"wrong-table-key\"\n",
    );
    let second = Settings::load(&second_path).expect("the colliding TOML paths are valid");
    let second_warning = second
        .warnings()
        .iter()
        .find(|warning| warning.contains("terminal.scrollback_lines"))
        .expect("the nested-table type warning");
    assert!(
        second_warning.contains("settings.toml:3:"),
        "the invalid nested table key keeps its own line: {second_warning}"
    );
    assert_eq!(second.int_or_default("terminal.scrollback_lines"), 123);
}

#[test]
fn programmatic_wrong_type_does_not_claim_a_source_line() {
    let mut settings = Settings::default();
    let profile = [(
        "terminal.scrollback_lines".to_string(),
        toml::Value::String("not-an-integer".to_string()),
    )]
    .into_iter()
    .collect();

    settings.apply_profile("web-1", &profile).unwrap();

    let warning = settings.warnings().last().expect("profile warning");
    assert!(
        warning.contains("must be int"),
        "the wrong type is reported: {warning}"
    );
    assert!(
        !warning.contains(":0:"),
        "a programmatic value has no source line to report: {warning}"
    );
    assert!(
        warning.contains("line unavailable"),
        "a programmatic value explicitly has no source location: {warning}"
    );
}

/// A profile does **not** become the base value. Before this fix `load` flattened
/// `[profiles.*]` into `values` wholesale, so:
/// * `config get transfer.max_channels` reported the profile value as if it were
///   the base one, and
/// * `config set transfer.max_channels 24` wrote 24 and the next `load`
///   immediately returned the profile value — the message "success", while the
///   value had not changed.
///
/// Both query shapes are part of the same claim, so it is one test: reading must
/// return the **default** value of the schema, and a profile keeps its own on the
/// side.
#[test]
fn a_profile_does_not_write_its_values_into_the_base() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "[transfer]\nmax_files = 8\n\n[profiles.wan]\ntransfer.max_channels = 16\n",
    );
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(8),
        "the base value comes from `[transfer]`"
    );
    assert_eq!(
        s.get("transfer.max_channels").and_then(|v| v.as_integer()),
        Settings::default()
            .get("transfer.max_channels")
            .and_then(|v| v.as_integer()),
        "the profile value must not be reported as the base value"
    );
    assert_eq!(
        s.get("transfer.chunk_size_kb").and_then(|v| v.as_integer()),
        Some(4096)
    );
}

#[test]
fn apply_profile_changes_only_listed_keys() {
    let mut s = Settings::default();
    let before = s.get("transfer.max_files").and_then(|v| v.as_integer());
    let mut profile = BTreeMap::new();
    profile.insert(
        "transfer.max_channels".to_string(),
        toml::Value::Integer(32),
    );
    s.apply_profile("custom", &profile).unwrap();

    assert_eq!(
        s.get("transfer.max_channels").and_then(|v| v.as_integer()),
        Some(32)
    );
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        before
    );
}

#[test]
fn apply_unknown_profile_is_an_error() {
    let mut s = Settings::default();
    assert_eq!(
        s.apply_profile("missing", &BTreeMap::new()).unwrap_err(),
        ConfigError::ProfileNotFound("missing".into())
    );
}

#[test]
fn dotted_set_updates_the_value() {
    let mut s = Settings::default();
    s.set("transfer.max_files", "16").unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(16)
    );
}

#[test]
fn set_of_unknown_key_is_an_error() {
    let mut s = Settings::default();
    assert_eq!(
        s.set("transfer.no_such_key", "1").unwrap_err(),
        ConfigError::UnknownKey {
            key: "transfer.no_such_key".into()
        }
    );
}

#[test]
fn set_of_wrong_type_is_an_error_with_action() {
    let mut s = Settings::default();
    let e = s.set("transfer.max_files", "abc").unwrap_err();
    assert!(e.to_string().contains("int"), "{e}");
}

#[test]
fn list_is_sorted_and_covers_the_whole_schema() {
    let s = Settings::default();
    let l = s.list();
    assert_eq!(l.len(), SPECS.len());
    let keys: Vec<&str> = l.iter().map(|(k, _)| *k).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted, "the CLI output must be stable");
}

#[test]
fn dump_schema_lists_every_key_with_default_and_range() {
    let s = Settings::default();
    let dump = s.dump_schema();
    for spec in SPECS {
        assert!(
            dump.contains(spec.key),
            "the schema does not contain the key {}",
            spec.key
        );
        assert!(
            dump.contains(spec.default),
            "the schema does not contain the default value for {}",
            spec.key
        );
    }
    assert!(
        dump.contains("1..64"),
        "the range for transfer.max_files is not written out"
    );
    assert!(dump.contains("bool"), "the types are not written out");
}

/// **Every enum key prints the values it accepts**, and prints them from the schema's own
/// `allowed` list rather than out of its description.
///
/// ## Why this is a test and not a paragraph
///
/// `ui.theme`'s description said "theme name from themes.toml" — a file that has never
/// existed in this repository — so `emt config dump-schema` showed a reader a key
/// whose type is `string`, whose range is `-`, and whose legal values were nowhere. Every
/// other enum key hid the same information in prose that each author had to remember to
/// write by hand, and `docs/guide/gen-settings-reference.py` recovers it with a heuristic:
/// split the description on `" | "` and hope. The dump now prints it, so the heuristic has
/// something real to find, and this test is what says "for **every** enum key".
#[test]
fn the_dump_lists_the_allowed_values_of_every_enum_key() {
    let dump = Settings::default().dump_schema();
    let enums: Vec<_> = SPECS.iter().filter(|s| s.allowed.is_some()).collect();
    assert!(
        enums.len() > 30,
        "the schema has far fewer enum keys than that, so this test is not looking at the \
         surface it claims to"
    );
    for spec in enums {
        let line = dump
            .lines()
            .find(|l| l.starts_with(&format!("{} | ", spec.key)))
            .unwrap_or_else(|| panic!("the dump has no line for {}", spec.key));
        for value in spec.allowed.unwrap() {
            assert!(
                line.contains(value),
                "`{}` accepts `{value}` but the dump does not print it:\n  {line}",
                spec.key
            );
        }
    }
}

/// The values are printed **once**: the description is a sentence, and a description that
/// repeats the list produces a line with the same two values in it twice
/// (`browser | last | empty — browser | last | empty`), which is what the dump said for
/// 38 keys until the list was taken out of the sentence.
#[test]
fn an_enum_description_does_not_repeat_its_allowed_values() {
    for spec in SPECS.iter().filter(|s| s.allowed.is_some()) {
        let after_the_values = spec
            .doc
            .split_once(" — ")
            .map(|(_, tail)| tail)
            .unwrap_or(spec.doc);
        assert!(
            !after_the_values.contains(" | "),
            "`{}` still spells its allowed values out in the description, so the dump \
             prints them twice:\n  {:?}",
            spec.key,
            spec.doc
        );
    }
}

/// **Every theme `themes.rs` defines is a value `ui.theme` accepts**, and the value it
/// falls back to is one of them.
///
/// The five names were written out twice — once as the theme table and once as the schema's
/// allowed list — and only a test in another crate stood between them. `ALL_THEME_NAMES` is
/// now read out of the table by a `const fn`, so this test cannot fail for the reason it
/// was written; it is kept because it is the sentence that says so, and because it checks
/// the **behaviour** (`Settings::set` accepts it), which the derivation does not.
#[test]
fn every_theme_themes_rs_defines_is_accepted_by_the_schema() {
    let names = emuterra_session::themes::names();
    assert_eq!(names.len(), 6, "the six shipped themes: {names:?}");
    for name in &names {
        assert!(
            !name.is_empty(),
            "an empty name is in `ui.theme`'s allowed list, and a person who typed nothing \
             would be told they chose it: {names:?}"
        );
        let mut s = Settings::default();
        s.set("ui.theme", name).unwrap_or_else(|e| {
            panic!("`{name}` is defined in themes.rs but the schema refuses it: {e}")
        });
        assert_eq!(s.get_str("ui.theme"), Some(*name));
    }
}

/// A name no theme defines is refused, and the refusal **names all six**.
///
/// The message is the only place a person learns what the alternatives are after typing
/// the wrong one, so a message that said only "not allowed" would leave them reading the
/// schema file to find out.
#[test]
fn an_unknown_theme_is_refused_and_the_message_names_the_six() {
    let mut s = Settings::default();
    let e = s
        .set("ui.theme", "solarized-dark")
        .expect_err("a theme nobody defines is not a value");
    assert!(
        matches!(&e, ConfigError::BadValue { key, .. } if key == "ui.theme"),
        "{e:?}"
    );
    let msg = e.to_string();
    for name in emuterra_session::themes::names() {
        assert!(
            msg.contains(name),
            "the refusal does not name `{name}`: {msg}"
        );
    }
    // And the schema's own default is one of them: a default the schema rejects would make
    // a `settings.toml` that names nothing worse than one that names the default.
    assert_eq!(
        Settings::default().get_str("ui.theme"),
        Some(emuterra_session::themes::DEFAULT_THEME)
    );
}

#[test]
fn no_string_setting_can_hold_a_secret() {
    // Settings are printed in `--json`, in the log and in `config list`, so the
    // user must not be able to write a password into a setting. The property
    // that guarantees this: a key whose name sounds like a secret (`password`,
    // `secret`, `token`, `key`) MUST be a switch (bool) or a number — never a
    // string something is written into.
    //
    // ## The one named exception: the **binding keys**
    //
    // The thirty-six binding keys hold a **key sequence** and are validated by
    // the **grammar** (`keybinds::is_sequence`) and not by a list of values —
    // a list is what the author thought of, and the sequence a person presses
    // is not always in it.
    //
    // The exception is **safe**, and the reason is provable rather than
    // asserted: a sequence must hold **a modifier's name or be a named key**,
    // so a password cannot be one. `hunter2` is neither — it is a word, not a
    // sequence — and the grammar refuses it. That is why the exception can be
    // named here instead of the rule being bent.
    let suspicious = ["password", "secret", "token", "passphrase", "key"];
    for spec in SPECS {
        let name = spec.key.to_lowercase();
        if !suspicious.iter().any(|s| name.contains(s)) {
            continue;
        }
        let is_switch = matches!(spec.kind, Kind::Bool | Kind::Int);
        let is_constrained_enum = spec.kind == Kind::Str && spec.allowed.is_some();
        // The **named exception**: a binding key, and nothing else.
        let is_a_binding = spec.kind == Kind::Str && spec.grammar.is_some();
        assert!(
            is_switch || is_constrained_enum || is_a_binding,
            "{} sounds like a secret but is a {} with free text — a password would be written into the settings file. Deliberately: either a switch (bool/int), an enum with a fixed set of values, or a binding key (a key sequence, which cannot spell a secret).",
            spec.key,
            spec.kind.as_str()
        );
    }
    // The exception is only the exception while the **grammar** refuses a
    // secret — so the rule is checked here and not only asserted.
    for secret in ["hunter2", "secret", "correct horse battery staple"] {
        assert!(
            !emuterra_session::keybinds::is_sequence(secret),
            "the grammar holds `{secret}`, and the exception would be a hole"
        );
    }
}

/// The **grammar** of a binding key, and the schema that runs it.
///
/// `ctrl+shift+q` is a value the schema must **accept**, so the value the grammar
/// does **not** hold is a different one, and the test names it.
#[test]
fn the_schema_refuses_a_value_the_grammar_does_not_hold() {
    let mut s = Settings::default();
    for value in ["hunter2", "ctrl+shift+q extra", "q", "ctrl+"] {
        let err = s
            .set("terminal.quit_key", value)
            .expect_err("a value the grammar does not hold must be refused");
        match err {
            ConfigError::BadGrammar {
                key,
                value: got,
                reason,
                ..
            } => {
                assert_eq!(key, "terminal.quit_key");
                assert_eq!(got, value, "the message must name the value");
                assert!(
                    reason.contains("sequence"),
                    "the message must carry the rule: {reason}"
                );
            }
            other => panic!("the refusal must be a grammar refusal, not {other:?}"),
        }
    }
    // The **default** is still in force: a refused value is not applied.
    assert_eq!(
        s.str_or_default("terminal.quit_key"),
        "ctrl+q",
        "a refused value must not be in force"
    );
}

#[test]
fn the_schema_accepts_a_sequence_the_grammar_holds() {
    let mut s = Settings::default();
    // A sequence that is not one of a fixed list.
    s.set("terminal.quit_key", "ctrl+shift+q")
        .expect("a sequence the grammar holds is accepted");
    assert_eq!(s.str_or_default("terminal.quit_key"), "ctrl+shift+q");
    // A chord, too: the grammar holds two steps.
    s.set("ui.search_key", "ctrl+k t")
        .expect("a chord is a sequence the grammar holds");
    assert_eq!(s.str_or_default("ui.search_key"), "ctrl+k t");
}

/// The **file** is refused the same way, and the refusal is **named**.
#[test]
fn a_binding_the_grammar_does_not_hold_is_refused_by_the_file_too() {
    let d = tmp();
    let p = write_cfg(&d, "[terminal]\nquit_key = \"hunter2\"\n");
    let s = Settings::load(&p).expect("the file parses");
    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("quit_key"))
        .expect("a value the grammar does not hold must be reported");
    assert!(
        w.contains("sequence"),
        "the warning must name the rule: {w}"
    );
    // The schema's own default is in force, because the file's value was not.
    assert_eq!(s.str_or_default("terminal.quit_key"), "ctrl+q");
}

#[test]
fn free_text_defaults_cannot_look_like_payloads() {
    // A free-text string is a path or a character set. Its default value must
    // not contain a space (that would be text shown to the user) nor a colon
    // (that would be the `key=value` shape). An exception must be named.
    const KNOWN_NON_EMPTY: &[(&str, &str)] = &[
        (
            "terminal.double_click_word_chars",
            "character set for double-click word selection — contains ':' deliberately",
        ),
        (
            "ai.mcp.listen",
            "the MCP server's listen address — 'host:port' contains ':' deliberately",
        ),
    ];
    for spec in SPECS {
        if spec.kind != Kind::Str || spec.allowed.is_some() || spec.default.is_empty() {
            continue;
        }
        if KNOWN_NON_EMPTY.iter().any(|(k, _)| *k == spec.key) {
            continue;
        }
        assert!(
            !spec.default.chars().any(|c| c.is_whitespace() || c == ':'),
            "{} has the default value \"{}\" which looks like a payload (space or \
             colon) — either add it to KNOWN_NON_EMPTY with a justification",
            spec.key,
            spec.default
        );
    }
}

#[test]
fn every_enum_default_is_among_its_allowed_values() {
    for spec in SPECS {
        let Some(allowed) = spec.allowed else {
            continue;
        };
        assert!(
            allowed.contains(&spec.default),
            "{}: the default {} is not among the allowed values {:?}",
            spec.key,
            spec.default,
            allowed
        );
    }
}

#[test]
fn invalid_enum_value_is_rejected_with_the_allowed_list() {
    let d = tmp();
    let p = write_cfg(&d, "[ssh]\npassword_policy = \"some-anything\"\n");
    let s = Settings::load(&p).unwrap();
    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("password_policy"))
        .expect("an enum value outside the set must be reported");
    assert!(
        w.contains("always"),
        "the message must list the allowed values: {w}"
    );
}

#[test]
fn profile_name_is_not_part_of_the_key() {
    let d = tmp();
    let p = write_cfg(&d, "[profiles.wan]\ntransfer.max_channels = 24\n");
    let s = Settings::load(&p).unwrap();
    let prof = s.profile("wan").unwrap();
    assert_eq!(
        prof.get("transfer.max_channels")
            .and_then(|v| v.as_integer()),
        Some(24),
        "the key in the profile is dotted (`transfer.max_channels`), the profile name is not part of the key"
    );
    assert!(
        !prof.contains_key("wan.transfer.max_channels"),
        "the profile name does not enter the key: {:?}",
        prof.keys().collect::<Vec<_>>()
    );
    assert!(
        s.warnings().is_empty(),
        "a profile must not leave warnings: {:?}",
        s.warnings()
    );
}

/// `update` on a file that is not valid TOML does **not** overwrite the file with
/// defaults: the old logic called `load(...).unwrap_or_default()` and then wrote
/// that picture, so a single typo in `settings.toml` permanently deleted the
/// settings without a single message. Now `update` returns an error, the file
/// stays for repair, and the directory is left without leftover files.
///
/// The error is **typed** (`Parse`, with a path), not `Io` with a message in the
/// text: `emt config set` must distinguish a file that is unreadable from
/// one that is damaged, and a script that distinguishes "fix the permissions"
/// from "fix the file" must not have to match on strings.
#[test]
fn update_does_not_overwrite_a_corrupt_file() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer\nmax_files = 4\n");
    let pre = std::fs::read_to_string(&p).unwrap();

    let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
    assert!(
        matches!(&e, ConfigError::Parse { path, .. } if path == &p),
        "a corrupt file must return `Parse` with a path, not be overwritten: {e:?}"
    );
    assert!(
        e.to_string().contains("cannot parse"),
        "the message says what happened: {e}"
    );
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        pre,
        "the content of the file to repair stays untouched"
    );
    let names: Vec<String> = std::fs::read_dir(d.path())
        .unwrap()
        .map(|x| x.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["settings.toml".to_string()],
        "no leftover lock nor temporary file"
    );
}

/// `load` distinguishes "there is no file" from "the file exists and cannot be
/// read".
///
/// The old logic mapped every `read_to_string` error to `Ok(default)`, so
/// `EACCES`/`EISDIR`/`EIO` looked like the settings simply were not set yet. For
/// `config get`/`list` that is harmless (the file may not exist); for `config set`
/// it is not: `rename` replaces the file on the strength of the **directory**
/// permission, so "I do not see the file" + "replace the file" = all settings
/// deleted without a message.
#[test]
fn an_unreadable_file_is_an_error_not_an_empty_default() {
    let d = tmp();

    // No file → default values, and that is **not** an error.
    let s = Settings::load(&d.path().join("missing.toml")).expect("no file = defaults");
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(4)
    );

    // The path exists but is not readable as a file (`read` on a directory gives
    // `EISDIR` for every user, so this is deterministic even without `root`).
    let p = d.path().join("directory-instead-of-file");
    std::fs::create_dir(&p).unwrap();

    let e = Settings::load(&p).unwrap_err();
    assert!(
        matches!(&e, ConfigError::Unreadable { path, .. } if path == &p),
        "the path exists and is not readable as a file → `Unreadable`, not the default \
         values: {e:?}"
    );
    assert!(
        names(&e.to_string(), &p),
        "the message names the file that cannot be read: {e}"
    );
}

/// `update` on a file that **exists but cannot be read** does not overwrite it
/// with defaults and leaves nothing behind.
///
/// The motivation is concrete: one `sudo emt config set` leaves root's
/// `settings.toml` with `0600` in the user's config directory; the next
/// `config set` as that user cannot read the file, and `rename` does not need
/// permission on the file — only on the directory. Before this fix the next
/// `config set` would silently delete all settings from that file.
///
/// The second case on the same edge is `mode 0000`, which here **cannot** be
/// provoked as root (`root` reads everything); therefore `EISDIR` is used as the
/// deterministic representative of the same `Err(e) => …` edge, and `EACCES` is
/// skipped on root runners with a loud message.
#[cfg(unix)]
#[test]
fn update_does_not_overwrite_a_file_it_cannot_read() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nmax_files = 4\n");
    let pre = std::fs::read_to_string(&p).unwrap();

    // `EACCES`: the file exists, the content is valid, but this user cannot read
    // it. Under `root` that is impossible, so the case is skipped — `EISDIR`
    // below covers the same edge.
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::metadata(&p).unwrap().uid() == 0 && std::fs::read_to_string(&p).is_ok() {
        eprintln!("skipped: the test runs as uid 0, `mode 0000` is not an obstacle for reading");
    } else {
        let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
        assert!(
            matches!(&e, ConfigError::Unreadable { .. }),
            "a file that cannot be read is an error, not the default values: {e:?}"
        );
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    // `EISDIR`: the path exists and is not readable as a file. The user situation
    // that the real bug described (root's `0600`) cannot always be provoked,
    // but a path that exists and is not a file can be.
    let q = d.path().join("settings2.toml");
    std::fs::create_dir(&q).unwrap();
    let e = Settings::update(&q, "transfer.max_files", "16").unwrap_err();
    assert!(
        matches!(&e, ConfigError::Unreadable { .. }),
        "a directory at the settings path is `Unreadable`: {e:?}"
    );

    // Neither of these two cases may touch the file nor leave a trace.
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        pre,
        "the content of the file we could not read stays untouched"
    );
    assert!(
        q.is_dir(),
        "the directory at the settings path was not replaced by a file"
    );
    let mut names: Vec<String> = std::fs::read_dir(d.path())
        .unwrap()
        .map(|x| x.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["settings.toml".to_string(), "settings2.toml".to_string()],
        "the error happens **before** taking the lock: no `.lock`, no `.tmp`"
    );
}

/// `config set` must not delete what the schema does not describe.
///
/// "We do **not** delete unknown keys (they stay for newer versions). Before the
/// fix `save` was a picture of the schema, so every `config set` dropped the
/// profiles and every key the schema does not describe — not only the ones the
/// user never touched.
///
/// The claim is about the **content of the file after the write**, not about the
/// message: the message of a `config set` that exits with 0 is always "success",
/// so a claim about it would be meaningless. The comparison is on the parsed
/// document (`save` writes only differing values, so order and empty lines do not
/// blur the claim).
#[test]
fn config_set_deletes_neither_profiles_nor_unknown_keys() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "# added by hand, the schema does not know these keys\n\
         list_key = 7\n\
         \n\
         [transfer]\n\
         max_files = 8\n\
         my_unknown = 1\n\
         \n\
         [links]\n\
         unknown_in_a_known_section = true\n\
         \n\
         [profiles.wan]\n\
         transfer.max_channels = 16\n\
         \n\
         [profiles.local]\n\
         transfer.max_ssh_connections = 4\n\
         terminal.scrollback_lines = 50000\n\
         \n\
         # not a settings table, but a key the user wrote\n\
         [profiles]\n\
         spare = 5\n",
    );

    Settings::update(&p, "general.start_tab", "last").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap())
        .expect("the written file is valid TOML");
    // A section by name — panics if it was deleted, because that is exactly the
    // claim.
    let section = |name: &str| -> &toml::Table {
        doc.get(name)
            .and_then(|v| v.as_table())
            .unwrap_or_else(|| panic!("section `[{name}]` was deleted by `config set`"))
    };
    // A number from `section.key`.
    let number = |name: &str, key: &str| -> Option<i64> {
        section(name).get(key).and_then(|v| v.as_integer())
    };

    // ── the value that was written ───────────────────────────────────────────
    assert_eq!(
        section("general").get("start_tab").and_then(|v| v.as_str()),
        Some("last")
    );

    // ── schema values that were in the file ──────────────────────────────────
    assert_eq!(number("transfer", "max_files"), Some(8));

    // ── keys the schema does not describe ────────────────────────────────────
    assert_eq!(
        doc.get("list_key").and_then(|v| v.as_integer()),
        Some(7),
        "a key at the top of the document"
    );
    assert_eq!(
        number("transfer", "my_unknown"),
        Some(1),
        "a key in a section the schema describes"
    );
    assert_eq!(
        section("links")
            .get("unknown_in_a_known_section")
            .and_then(|v| v.as_bool()),
        Some(true),
        "a wholly unknown section"
    );

    // ── profiles, with their values and order ────────────────────────────────
    let profiles_tbl = section("profiles");
    for (name, key, expected) in [
        ("wan", "max_channels", 16i64),
        ("local", "max_ssh_connections", 4),
    ] {
        assert_eq!(
            profiles_tbl
                .get(name)
                .and_then(|v| v.as_table())
                .and_then(|t| t.get("transfer"))
                .and_then(|v| v.as_table())
                .and_then(|t| t.get(key))
                .and_then(|v| v.as_integer()),
            Some(expected),
            "profile `{name}` was deleted or changed by `config set`"
        );
    }
    assert_eq!(
        profiles_tbl
            .get("local")
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("terminal"))
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("scrollback_lines"))
            .and_then(|v| v.as_integer()),
        Some(50000),
        "a profile with keys from two sections"
    );
    assert_eq!(
        profiles_tbl.get("spare").and_then(|v| v.as_integer()),
        Some(5),
        "a member of `profiles` that is not a settings table is kept verbatim: {profiles_tbl:?}"
    );

    // ── a profile key does **not** appear as a base value ────────────────────
    assert!(
        section("transfer").get("max_channels").is_none(),
        "the profile does not spill into the base keys: {:?}",
        section("transfer")
    );
}

/// Two profiles with the same key: `load` must neither merge them nor let
/// alphabetical order "win" (`toml::Table` is a `BTreeMap`, so the old flat apply
/// always ended with the same one — the last alphabetically — and not by the
/// user's choice).
#[test]
fn two_profiles_with_the_same_key_stay_separate() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "[profiles.wan]\ntransfer.max_channels = 16\n\n\
         [profiles.lokal]\ntransfer.max_channels = 2\n",
    );
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.profile("wan").unwrap()["transfer.max_channels"].as_integer(),
        Some(16)
    );
    assert_eq!(
        s.profile("lokal").unwrap()["transfer.max_channels"].as_integer(),
        Some(2),
        "the later one alphabetically must not win: every profile has its own value"
    );
    assert_eq!(
        s.profile_names(),
        vec!["lokal", "wan"],
        "the profile names are alphabetical and all present — the message about a missing profile \
         and `config list` both rely on this list"
    );
}

/// The only case in which the design ("we do not delete unknown keys")
/// **cannot** be honoured: the user wrote `transfer = 5`, and the schema writes
/// a table at that path (`[transfer]` with `max_files` and the rest). TOML holds
/// only one, so the key has to go — and therefore it is **named in a warning**,
/// instead of disappearing silently.
///
/// This is the only exception and must stay the only one: a key that can be
/// written is written (`config_set_deletes_neither_profiles_nor_unknown_keys`),
/// and this one is reported because it is impossible to keep it without breaking
/// the document.
#[test]
fn a_key_that_cannot_fit_the_schema_path_is_reported() {
    let d = tmp();
    let p = write_cfg(&d, "transfer = 5\n");
    let s = Settings::load(&p).unwrap();

    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("`transfer`"))
        .unwrap_or_else(|| {
            panic!(
                "a key that cannot be kept must be named: {:?}",
                s.warnings()
            )
        });
    assert!(
        w.contains("cannot be kept") && w.contains("transfer."),
        "the message says both what is in the way and which schema key stands on that path \
         (`transfer.*`, any of them — the claim is about the path being in the way): {w}"
    );

    // It is still written, but without it — and the file stays valid TOML.
    Settings::update(&p, "transfer.max_files", "8").expect("the write passes");
    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(
        doc["transfer"]["max_files"].as_integer(),
        Some(8),
        "the schema key is in its place"
    );
    assert!(
        doc.get("transfer").unwrap().as_integer().is_none(),
        "the scalar `transfer = 5` had to go (the schema writes a table there): {doc:?}"
    );
}

/// `profile` with a nonexistent name is an error with a name, not `None`: the
/// caller (`emt --profile …`) must know that the name is wrong, and it from
/// the message.
#[test]
fn a_missing_profile_is_an_error_with_a_name() {
    let d = tmp();
    let p = write_cfg(&d, "[profiles.wan]\ntransfer.max_channels = 16\n");
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.profile("missing").unwrap_err(),
        ConfigError::ProfileNotFound("missing".into())
    );
}

/// `activate_profile` is what a future `--profile` calls: it reads its own
/// profile and rewrites **only** the keys that profile contains.
#[test]
fn activate_profile_rewrites_only_the_profile_key() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "[transfer]\nmax_files = 8\n\n[profiles.wan]\ntransfer.max_channels = 16\n",
    );
    let mut s = Settings::load(&p).unwrap();

    s.activate_profile("wan").expect("the profile exists");

    assert_eq!(
        s.get("transfer.max_channels").and_then(|v| v.as_integer()),
        Some(16)
    );
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(8),
        "a key the profile does not contain stays the base one"
    );
    assert_eq!(
        s.get("transfer.chunk_size_kb").and_then(|v| v.as_integer()),
        Some(4096)
    );
    assert_eq!(
        s.activate_profile("missing").unwrap_err(),
        ConfigError::ProfileNotFound("missing".into())
    );
}

/// An unknown key is **kept** and reported without a claim that it was
/// discarded: the message "(ignored)" was true for `load` and false for the next
/// write, in which the same key was deleted.
#[test]
fn the_message_about_an_unknown_key_does_not_say_it_was_discarded() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nnew_key = 1\n");
    let s = Settings::load(&p).unwrap();
    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("new_key"))
        .expect("an unknown key is reported");
    assert!(
        !w.contains("ignored"),
        "the key is not discarded — it survives the write, and the message must say so: {w}"
    );
}

/// A key the profile does not describe does **not** enter the settings, and the
/// user hears why. Skipping it silently would mean "I applied 1 of the 2 things I
/// wrote" without a word.
#[test]
fn an_unknown_key_in_a_profile_is_reported_not_applied() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "[profiles.wan]\ntransfer.max_channels = 16\nunknown_key = 1\n",
    );
    let mut s = Settings::load(&p).unwrap();
    s.activate_profile("wan").expect("the profile exists");

    assert_eq!(
        s.get("transfer.max_channels").and_then(|v| v.as_integer()),
        Some(16),
        "the key the profile contains is applied"
    );
    let w = s
        .warnings()
        .iter()
        .find(|w| w.contains("unknown_key") && w.contains("profile"))
        .unwrap_or_else(|| {
            panic!(
                "a profile with no warning about an unknown key: {:?}",
                s.warnings()
            )
        });
    assert!(
        w.contains("not applied"),
        "the message says that the key was not applied: {w}"
    );

    // It is still on disk: `passthrough`/profile are kept verbatim.
    Settings::update(&p, "general.start_tab", "last").unwrap();
    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(
        doc["profiles"]["wan"]["unknown_key"].as_integer(),
        Some(1),
        "a profile key outside the schema survives `config set`: {doc:?}"
    );
}

/// A value of the **wrong type** in a profile is reported and not applied. The
/// choice here is different from the read path (where the value is repaired with
/// a clamp): `load` already has the value the user set and the repair is an
/// obvious intention, whereas here the value from the profile arrives only at the
/// moment of application and "apply it as written" is no decision of the user's.
#[test]
fn a_wrong_type_in_a_profile_is_reported_not_applied() {
    let d = tmp();
    let p = write_cfg(&d, "[profiles.wan]\ntransfer.max_files = \"lots\"\n");
    let mut s = Settings::load(&p).unwrap();
    s.activate_profile("wan").expect("the profile exists");

    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Settings::default()
            .get("transfer.max_files")
            .and_then(|v| v.as_integer()),
        "a value of the wrong type does not become a setting"
    );
    assert!(
        s.warnings()
            .iter()
            .any(|w| w.contains("max_files") && w.contains("profile")),
        "the warning names the key and the profile: {:?}",
        s.warnings()
    );
}

/// The message about a file that cannot be read writes `~/…` for a path under
/// the user's home directory. A path **outside** the home directory stays
/// full: `~` means nothing there, and the user entered `--config` themselves.
#[test]
fn the_message_about_an_unreadable_file_writes_a_tilde_under_home() {
    let Some(home) = dirs::home_dir() else {
        eprintln!("skipped: `dirs::home_dir()` is `None`");
        return;
    };
    // A file inside the home directory: `~` is readable by the user and shortens
    // the message, which otherwise repeats in the log and in the `--json` output.
    let d = match tempfile::tempdir_in(&home) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("skipped: cannot create a temporary directory in home ({e})");
            return;
        }
    };
    let p = d.path().join("settings.toml");
    std::fs::create_dir(&p).unwrap();

    let e = Settings::load(&p).unwrap_err();
    let msg = e.to_string();
    assert!(
        msg.contains("~/"),
        "the message shortens a path under home: {msg}"
    );
    assert!(
        !msg.contains(p.to_str().unwrap()),
        "the full path under home is redundant in the message: {msg}"
    );
}

// ── B1-1: an error from `emuterra-fsutil` reaches the user via `ConfigError` ──

/// The "lock is held" error **arises in `emuterra-fsutil`**:
/// `FileLock::acquire_with` does not know what `settings.toml` is (that crate
/// knows no schema), so it reaches the user through `ConfigError`. The
/// conversion must preserve both things the message claims — **which file** is
/// being locked and **how long it waited** — because a lost path means a message
/// without a file ("I cannot write"), and a lost wait means a message without an
/// action.
#[test]
fn the_lock_error_from_fsutil_reaches_lockheld_with_path_and_wait() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let foreign =
        emuterra_fsutil::FileLock::acquire_with(&p, emuterra_fsutil::LockOptions::new(0, 60_000))
            .expect("the first lock is free");

    // `wait_ms = 60` is deliberately greater than zero: with zero `waited_ms`
    // would be 0, which is the same as "the field is not filled in" — the claim
    // would have no proof.
    let from_fsutil =
        emuterra_fsutil::FileLock::acquire_with(&p, emuterra_fsutil::LockOptions::new(60, 60_000))
            .expect_err("the second lock does not pass while the first is held");

    let e: ConfigError = from_fsutil.into();

    match &e {
        ConfigError::LockHeld { path, waited_ms } => {
            assert_eq!(
                path, &p,
                "the error names the file being written, not the lock file: {e}"
            );
            assert!(
                *waited_ms >= 50,
                "the measured wait is lost in the conversion: {waited_ms} ms"
            );
        }
        other => panic!("lock held must be `LockHeld` (exit 8), and not {other:?}"),
    }
    let msg = e.to_string();
    assert!(
        msg.contains("cannot lock") && names(&msg, &p),
        "the message must name the file being written: {msg}"
    );
    assert!(
        msg.contains("general.lock_wait_ms"),
        "the message must offer an action: {msg}"
    );
    drop(foreign);
}

/// A path under the home directory in the message about a held lock is `~/…`, and
/// that **after** the error has passed through `emuterra-fsutil` and
/// `ConfigError`.
///
/// This is a guard, not a fix: `LockHeld` honoured `~` even before the
/// conversion. It fails only if the conversion starts writing the message in a
/// different way (`Io` with the `FsError` text), and then the user gets an
/// absolute path in a message that was meant to be readable.
#[test]
fn the_message_about_a_held_lock_under_home_has_a_tilde() {
    let home = dirs::home_dir().expect("`dirs` must see the home directory");
    let dir = home
        .join(".cache")
        .join(format!("emuterra-test-lock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the helper directory in `~/.cache` is created");
    let p = dir.join("settings.toml");
    std::fs::write(&p, "[general]\nlock_wait_ms = 60\n").unwrap();
    // A foreign lock, fresh: `lock_stale_ms` is the default 30 s.
    std::fs::write(emuterra_fsutil::FileLock::lock_path(&p), "").unwrap();

    let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
    let msg = e.to_string();

    assert!(
        matches!(&e, ConfigError::LockHeld { .. }),
        "a foreign lock is `LockHeld`: {e:?}"
    );
    assert!(
        msg.contains("~/"),
        "the message shortens a path under home: {msg}"
    );
    assert!(
        !msg.contains(dir.to_str().unwrap()),
        "the full path under home is redundant in the message: {msg}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ── The lock policy has **one** source of numbers ──────────────────────

/// The default lock policy that `emuterra-session` hands to `FileLock` must come
/// **from** `emuterra-fsutil`, and not from another place that rewrites the same
/// numbers.
///
/// `SPECS` (`general.lock_wait_ms` / `general.lock_stale_ms`) and
/// `emuterra_secrets::DEFAULT_LOCK_OPTIONS`. One could not simply "add a test".
/// Therefore the number lives in `emuterra_fsutil`, and the schema **takes** it
/// (`Spec::default` is `&'static str`, so it takes the same string from which
/// `LockOptions::from_schema_defaults` parses the number).
///
/// The test goes through the **executed code**, not through the text
/// `defaults.rs`: it reads `Settings::default()` (schema table → parsed values),
/// then `lock_options`, and requires that it is the same as
/// `from_schema_defaults()`. Restating the value in the schema would fail this
/// test; reformatting `defaults.rs` does not touch it — which is the reason the
/// test that read the file as text was deleted.
#[test]
fn the_default_lock_policy_comes_from_lock_options_not_from_another_place() {
    let from_schema = emuterra_session::lock_options(&Settings::default());
    let from_fsutil = emuterra_fsutil::LockOptions::from_schema_defaults();

    assert_eq!(
        from_schema, from_fsutil,
        "`lock_options(Settings::default())` and `LockOptions::from_schema_defaults()` \
         are two sources of the same value: the schema must no longer rewrite the lock \
         numbers"
    );
    // The number is still 5 s / 30 s — a claim that fails if somebody deliberately
    // changes the default value (and then writes a test, not a number in a comment).
    assert_eq!(from_schema.wait_ms, 5_000, "`general.lock_wait_ms` is 5 s");
    assert_eq!(
        from_schema.stale_ms, 30_000,
        "`general.lock_stale_ms` is 30 s"
    );
}

/// The schema does not restate the value: `Spec::default` for the two lock keys
/// **is** the constant from `emuterra-fsutil`, by reference.
///
/// This is the machine-readable form of the same claim as the test above, at the
/// level of the schema table: if somebody rewrote `"5000"` by hand, this
/// `assert_eq` fails, while `general.lock_wait_ms` still passes range and type
/// validation — so **nothing else** in the schema would report the disagreement.
#[test]
fn the_lock_keys_in_the_schema_do_not_repeat_the_number_but_take_it_from_fsutil() {
    let find = |key: &str| {
        SPECS
            .iter()
            .find(|s| s.key == key)
            .unwrap_or_else(|| panic!("the schema has no `{key}`"))
            .default
    };

    assert_eq!(
        find("general.lock_wait_ms"),
        emuterra_fsutil::SCHEMA_LOCK_WAIT_DEFAULT,
        "`general.lock_wait_ms` rewrites the number instead of taking the constant from \
         `emuterra-fsutil` — two places for one default value"
    );
    assert_eq!(
        find("general.lock_stale_ms"),
        emuterra_fsutil::SCHEMA_LOCK_STALE_DEFAULT,
        "`general.lock_stale_ms` rewrites the number instead of taking the constant from \
         `emuterra-fsutil` — two places for one default value"
    );
}

// ── B1-2: the `~` rule and in the messages this crate builds itself ──────────

/// A message this crate builds **itself** — here for `create_dir_all`, before any
/// lock — must honour the same `~` rule as the messages that arise in
/// `emuterra-fsutil`.
///
/// The reason for the test is concrete: `settings.toml` is in
/// `~/.config/emuterra`, so the message "cannot create
/// /home/<user>/.config/emuterra" looks like someone else's machine, while the
/// same situation in `bookmarks.rs` (which uses `display_path`) reads
/// `~/.config/emuterra`. The same bug, two languages.
#[test]
fn the_message_about_a_failed_directory_creation_under_home_has_a_tilde() {
    let home = dirs::home_dir().expect("`dirs` must see the home directory");
    let dir = home
        .join(".cache")
        .join(format!("emuterra-test-tilde-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the helper directory in `~/.cache` is created");
    // `config` is a **file**, not a directory: `create_dir_all` fails before the
    // lock, and that is the only way to provoke this step without `sudo` or `chmod`.
    let parent = dir.join("config");
    std::fs::write(&parent, "").expect("`config` is a file");

    let e =
        Settings::update(&parent.join("settings.toml"), "transfer.max_files", "16").unwrap_err();

    let message = e.to_string();
    let displayed = emuterra_session::display_path(&parent);
    assert!(
        displayed.starts_with("~/"),
        "this test is worth nothing unless `~` makes sense for this path: {displayed}"
    );
    assert!(
        message.contains(&displayed),
        "the message must use `~` ({displayed}): {message}"
    );
    assert!(
        !message.contains(parent.to_str().unwrap()),
        "the full path under home is redundant in the message: {message}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// `settings.toml` has no `schema = N`, and the field does not say what is in the file ──

/// The design: "Every file has `schema = N` in the header". "Every file has
/// `schema = N` in the header". A file this program has never once on disk — the
/// `settings.toml` that `config set` creates on a fresh install — has **nothing
/// to start** the `N → N+1` migration from, nor any way to tell it apart from a
/// file written by a newer version.
///
/// `bookmarks.toml` already has the same marker (`bookmarks.rs`), so the two
/// configuration files of the program had two rules.
#[test]
fn a_fresh_settings_file_has_a_version_marker() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    assert!(
        !p.exists(),
        "precondition of the claim: there is no file before `config set` (otherwise this is not a fresh install)"
    );

    Settings::update(&p, "transfer.max_files", "8").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap())
        .expect("the written file is valid TOML");
    assert_eq!(
        doc.get("schema").and_then(|v| v.as_integer()),
        Some(i64::from(
            emuterra_session::defaults::SETTINGS_SCHEMA_VERSION
        )),
        "every file carries `schema = N` in the header: {doc:?}"
    );
}

/// `Settings::schema` must say **what is written in the file**, not what is
/// written in this build.
///
/// The claim is about the value (`as_integer` → `u32`), not about text: a
/// passthrough would keep the number in the file even without this field, so the
/// only proof that the number is read by exactly the field a migration would use
/// is this field.
#[test]
fn the_schema_field_reports_the_number_from_the_file_not_from_the_build() {
    let d = tmp();
    let p = write_cfg(&d, "schema = 7\n\n[transfer]\nmax_files = 12\n");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap().lines().next(),
        Some("schema = 7"),
        "precondition of the claim: the file carries `schema = 7`"
    );

    let s = Settings::load(&p).expect("the file loads");

    assert_eq!(
        s.schema, 7,
        "`Settings::schema` must be the number from the file, not from the build"
    );
    assert!(
        s.schema != emuterra_session::defaults::SETTINGS_SCHEMA_VERSION,
        "precondition of the claim: the number in the file differs from the version of this build — \
         otherwise reading from the file is indistinguishable from the constant in the build"
    );
}

/// A file with a `schema` greater than the version of this build must report a
/// warning and keep **its own** number on write — it must not be lowered to the
/// version of this build.
///
/// Lowering to `2` is the mechanism by which a newer version of the program loses
/// the marker of its own format, and with it the right to a migration. This is
/// **not** the keeping of an unknown key (`passthrough`) — the number is read
/// into `s.schema`, so the exit from the test says **which** field carries it.
#[test]
fn a_higher_schema_is_reported_and_is_not_lowered_to_the_build_version() {
    let d = tmp();
    let p = write_cfg(&d, "schema = 7\n\n[transfer]\nmax_files = 12\n");

    let s = Settings::load(&p).expect("the file loads");
    assert!(
        s.warnings().iter().any(|w| w.contains("schema")),
        "a file from a newer version is reported to the user: {:?}",
        s.warnings()
    );

    Settings::update(&p, "transfer.max_files", "16").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(
        doc.get("schema").and_then(|v| v.as_integer()),
        Some(7),
        "`schema = 7` must not become `schema = 2` at `config set`: {doc:?}"
    );
    assert_eq!(
        doc["transfer"]["max_files"].as_integer(),
        Some(16),
        "precondition of the claim: the write really happened and the file was not merely rewritten: {doc:?}"
    );
}

/// A `schema` of the wrong type (`schema = "three"`) must not vanish: the design
/// says we do not delete unknown keys, and this key is known but **unreadable**
/// for a migration — deleting it turns it into "this build saw `schema` and
/// decided to replace it", a claim nobody confirmed.
///
/// Therefore the path is the same as for any other key the schema does not
/// describe: a warning + keeping it verbatim.
#[test]
fn a_wrong_typed_schema_is_reported_and_not_deleted() {
    let d = tmp();
    let p = write_cfg(&d, "schema = \"three\"\n\n[transfer]\nmax_files = 12\n");

    let s =
        Settings::load(&p).expect("a marker of the wrong type does not bring down the whole file");
    assert!(
        s.warnings().iter().any(|w| w.contains("schema")),
        "a marker of the wrong type is reported: {:?}",
        s.warnings()
    );

    Settings::update(&p, "transfer.max_files", "16").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(
        doc.get("schema").and_then(|v| v.as_str()),
        Some("three"),
        "a marker of the wrong type is kept verbatim instead of being replaced by a number: {doc:?}"
    );
}

/// `profiles = 5` at the top of `settings.toml` must not vanish at the first
/// `config set`.
///
/// The finding was twofold: the branch that keeps unknown keys **excludes**
/// `profiles` from its pass, and the branch that reads profiles wants a table.
///
/// The claim also carries **that the write happened**: without it the test would
/// fail in the opposite direction (when `config set` did not write at all) and not
/// on the loss of the key.
#[test]
fn profiles_that_is_not_a_table_is_reported_and_does_not_vanish() {
    let d = tmp();
    let p = write_cfg(&d, "profiles = 5\n\n[transfer]\nmax_files = 8\n");

    let s = Settings::load(&p).expect("a scalar `profiles` does not bring down the whole file");
    assert!(
        s.warnings().iter().any(|w| w.contains("profiles")),
        "`profiles = 5` is reported instead of passing silently: {:?}",
        s.warnings()
    );

    Settings::update(&p, "transfer.max_files", "16").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap())
        .expect("the written file is valid TOML");
    assert_eq!(
        doc.get("profiles").and_then(|v| v.as_integer()),
        Some(5),
        "a scalar `profiles` survives `config set`: {doc:?}"
    );
    assert_eq!(
        doc["transfer"]["max_files"].as_integer(),
        Some(16),
        "precondition of the claim: the write really happened and the file was not merely rewritten: {doc:?}"
    );
}

/// The same thing for a **list** (`profiles = []`) — `as_table` fails there too,
/// and the difference between "I did not see the key" and "I saw it and did
/// something with it" does not matter to the user: in both cases the key has to
/// stay in the file.
///
/// Separate from the previous test because two values are two branches of
/// `as_table`, and a test that covers only one leaves the other unchecked.
#[test]
fn profiles_that_is_a_list_is_also_kept() {
    let d = tmp();
    let p = write_cfg(&d, "profiles = []\n\n[transfer]\nmax_files = 8\n");

    Settings::update(&p, "transfer.max_files", "16").expect("the write passes");

    let doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(
        doc.get("profiles")
            .and_then(|v| v.as_array())
            .map(|a| a.len()),
        Some(0),
        "`profiles = []` survives `config set` as an empty list: {doc:?}"
    );
}

/// The message about a held lock must be `~/…`, without the name of the lock
/// file.
///
/// Three claims in one exit because all three fail together: a message that
/// carries the full path, a message that names `settings.toml.lock`, and a message
/// that does not say what to do.
///
/// This does **not** cover the two lock-file creation errors from
/// `emuterra-fsutil` — those arise in another crate and have another owner.
#[test]
fn the_message_about_a_held_lock_does_not_name_the_lock_file() {
    let home = dirs::home_dir().expect("`dirs` must see the home directory");
    let dir = home
        .join(".cache")
        .join(format!("emuterra-test-lock-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the helper directory in `~/.cache` is created");
    let p = dir.join("settings.toml");
    std::fs::write(&p, "[general]\nlock_wait_ms = 60\n").unwrap();
    // A foreign lock, fresh: `lock_stale_ms` is the default 30 s.
    let lock_name = emuterra_fsutil::FileLock::lock_path(&p);
    std::fs::write(&lock_name, "").unwrap();

    let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
    let msg = e.to_string();

    let displayed = emuterra_session::display_path(&p);
    assert!(
        displayed.starts_with("~/"),
        "this test is worth nothing unless `~` makes sense for this path: {displayed}"
    );
    assert!(
        msg.contains(&displayed),
        "the message names the file being written, by the `~` rule: {msg}"
    );
    assert!(
        !msg.contains(dir.to_str().unwrap()),
        "the full path under home is redundant in the message: {msg}"
    );
    assert!(
        !msg.contains("settings.toml.lock"),
        "the user must not see the lock file name: {msg}"
    );
    assert_eq!(
        lock_name.file_name().and_then(|n| n.to_str()),
        Some("settings.toml.lock"),
        "precondition of the claim: the name the message must not show"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same message for `bookmarks.toml`: `BookmarkStore::locked_edit` takes the
/// lock by another route (`?` via `From<FsError>`), so the path to the same
/// message is different and the claim of the previous test does not cover it.
///
/// Two tests because there are two writers: `Settings::update` builds the message
/// from `ConfigError` fields, and this one from the `FsError` conversion — and
/// the conversion is exactly the place where the path could be lost or could come
/// back absolute.
#[test]
fn the_message_about_a_held_bookmark_lock_also_has_a_tilde() {
    let home = dirs::home_dir().expect("`dirs` must see the home directory");
    let dir = home
        .join(".cache")
        .join(format!("emuterra-test-lock-bm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the helper directory in `~/.cache` is created");
    let p = dir.join("bookmarks.toml");
    std::fs::write(&p, "").unwrap();
    std::fs::write(dir.join("settings.toml"), "[general]\nlock_wait_ms = 60\n").unwrap();
    let lock_name = emuterra_fsutil::FileLock::lock_path(&p);
    std::fs::write(&lock_name, "").unwrap();

    let s = emuterra_session::bookmarks::BookmarkStore::with_settings(
        p.clone(),
        dir.join("settings.toml"),
    );
    let e = s
        .upsert(emuterra_session::bookmarks::Bookmark::default())
        .unwrap_err();
    let msg = e.to_string();

    let displayed = emuterra_session::display_path(&p);
    assert!(
        displayed.starts_with("~/"),
        "this test is worth nothing unless `~` makes sense for this path: {displayed}"
    );
    assert!(
        msg.contains(&displayed),
        "the message names the file being written, by the `~` rule: {msg}"
    );
    assert!(
        !msg.contains(dir.to_str().unwrap()),
        "the full path under home is redundant in the message: {msg}"
    );
    assert!(
        !msg.contains("bookmarks.toml.lock"),
        "the user must not see the lock file name: {msg}"
    );
    assert_eq!(
        lock_name.file_name().and_then(|n| n.to_str()),
        Some("bookmarks.toml.lock"),
        "precondition of the claim: the name the message must not show"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same message for a path **outside** the home directory must keep the
/// full path — otherwise the user cannot find the file the message describes.
/// **Unix-only, and the reason is the premise, not the code.**
///
/// The claim is that a path **outside** the user's home is written out in full,
/// because abbreviating it to `~` would be a lie. This test builds that path with
/// `tempfile::tempdir()`, and on Windows that is `~/AppData/Local/Temp/...` —
/// **inside** the home directory — so the premise cannot be produced without
/// administrator rights, which a test must not demand. It failed on a real
/// Windows machine against a message that was correct for the path it was given.
///
/// Two ways of asking "is this outside home" were tried and both are worse than
/// the gate: `dirs::home_dir()` reads the process-global `HOME`, which the
/// sibling tests in this file overwrite, so the answer depends on which test ran
/// last; and comparing `display_path(&p)` against the full path disagrees with
/// the message, because the message's `~` comes from a different home resolution
/// than the one a bare `display_path` call sees. A test whose setup cannot be
/// established should say so, not measure which way the ambiguity falls.
#[cfg(unix)]
#[test]

fn the_message_about_an_unreadable_file_outside_home_stays_full() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    std::fs::create_dir(&p).unwrap();

    let e = Settings::load(&p).unwrap_err();
    let msg = e.to_string();
    assert!(
        msg.contains(p.to_str().unwrap()),
        "a path outside home stays full (the message must not say only `~`): {msg}"
    );
    assert!(
        !msg.contains("~/"),
        "no `~` because the path is not under home: {msg}"
    );
}

/// ## The hole `get_num` closes
///
/// `toml::Value::as_float` returns `Some` **only** for `Value::Float`. An
/// `Integer` gives `None`, and `None` means "use the default" everywhere in this
/// codebase — so every setting a person wrote as a whole number was silently
/// discarded.
///
/// It hid itself well: `terminal.atlas_dim` defaults to 2048 and the schema's
/// default is 2048, so the one value anyone would have noticed was the one that
/// already agreed.
#[test]
fn a_number_written_as_an_integer_is_read_rather_than_ignored() {
    let mut s = Settings::default();
    s.set("ui.toolbar_height", "0")
        .expect("the schema has the key");
    assert_eq!(
        s.get("ui.toolbar_height"),
        Some(&toml::Value::Integer(0)),
        "the value is stored as an integer, which is what a person types"
    );
    assert_eq!(
        s.get_num("ui.toolbar_height"),
        Some(0.0),
        "an integer setting must be readable as a number"
    );
    // The defect this replaces: `as_float` on the same value.
    assert_eq!(
        s.get("ui.toolbar_height").and_then(toml::Value::as_float),
        None,
        "toml's as_float is strict about integers — which is why get_num exists \
         and why every caller that means a number uses it"
    );
}

/// Both writers **validate types**, so a string never reaches a numeric key —
/// and that is measured rather than assumed:
///
/// ```text
/// Settings::set("terminal.font_size", "\"18\"")
///   -> BadType { expected: "float", got: "\"18\"" }
/// Settings::load(file with font_size = "18")
///   -> the schema default, 13.0, and no error
/// ```
///
/// The second line is the one that matters for `get_num`: the loader **keeps**
/// the bad value's *effect* (the default) while reporting no error, which is the
/// same policy `RenderMetrics::from_settings` relies on — a window drawn at the
/// default size beats a window that refuses to appear.
#[test]
fn a_hand_written_file_is_read_whatever_toml_type_it_used() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    std::fs::write(
        &p,
        r#"
[terminal]
font_size = "18"

[ui]
tab_bar_height = 26.0
toolbar_height = 0
sidebar_width = 280
menu_bar_height = 20.5
"#,
    )
    .unwrap();
    let s = Settings::load(&p).unwrap();

    // An integer where the schema wants a float, and the reverse.
    assert_eq!(
        s.get_num("ui.sidebar_width"),
        Some(280.0),
        "an integer setting must be readable as a number"
    );
    // **Measured, and recorded rather than wished away:** `load` normalises a
    // value to the kind the schema declares, so `20.5` on an `Int` key arrives
    // already truncated.
    assert_eq!(
        s.get("ui.menu_bar_height"),
        Some(&toml::Value::Integer(20)),
        "load normalises 20.5 on an Int key to 20; this is the measured behaviour"
    );
    // A whole float where the schema wants an integer.
    assert_eq!(
        s.get_int("ui.tab_bar_height"),
        Some(26),
        "26.0 in a hand-edited file is an integer the person meant"
    );
    assert_eq!(s.get_num("ui.toolbar_height"), Some(0.0));
    // And a quoted number: the loader does not report an error, it falls back.
    assert_eq!(
        s.get_num("terminal.font_size"),
        Settings::default().get_num("terminal.font_size"),
        "a quoted number falls back to the schema's default, which is the loader's \
         documented policy for a value of the wrong type"
    );
}

#[test]
fn a_non_numeric_value_is_not_a_number() {
    let mut s = Settings::default();
    s.set("terminal.font_family", "Fira Code")
        .expect("the schema has the key");
    assert_eq!(
        s.get_num("terminal.font_family"),
        None,
        "a font family is not a number, and guessing would be worse than None"
    );
    assert_eq!(s.get_int("terminal.font_family"), None);
}

#[test]
fn a_key_that_is_not_in_the_schema_is_none_rather_than_a_default() {
    // `get_num` must not invent a value: the caller decides what a missing key
    // means, and a helper that supplied the default would make that decision
    // invisibly. A key the schema does not carry is the sharpest case — there is
    // no default to supply even in principle.
    let s = Settings::default();
    assert_eq!(s.get_num("ui.not_a_key_at_all"), None);
    assert_eq!(s.get_int("ui.not_a_key_at_all"), None);
}

/// A batch is the Settings page's **OK**: the page holds several pending values
/// and commits them in one write, so a concurrent writer's change cannot be lost
/// between two of the page's keys. The first claim is the plain one — every pair
/// the caller sent is in the file, and the file is still TOML.
#[test]
fn a_batch_leaves_every_pair_in_the_file() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "16".into()),
            ("transfer.max_channels".into(), "12".into()),
            ("ui.sidebar_width".into(), "400".into()),
        ],
    )
    .expect("three schema keys, three values the schema accepts");

    assert_eq!(
        outcomes,
        vec![ValueOutcome::Accepted; 3],
        "nothing was clamped and nothing was refused"
    );
    let doc: toml::Table =
        toml::from_str(&std::fs::read_to_string(&p).unwrap()).expect("the file parses");
    assert_eq!(doc["transfer"]["max_files"].as_integer(), Some(16));
    assert_eq!(doc["transfer"]["max_channels"].as_integer(), Some(12));
    assert_eq!(doc["ui"]["sidebar_width"].as_integer(), Some(400));
}

/// `update` is read → change → write of the **whole file**, so a batch must not
/// start from a blank image: a key the file already held and the batch did not
/// mention is still there afterwards. This is the same loss the lock prevents,
/// one layer up.
#[test]
fn a_batch_keeps_the_keys_that_were_already_in_the_file() {
    let d = tmp();
    let p = write_cfg(
        &d,
        "[transfer]\nchunk_size_kb = 8192\n\n[ui]\ntheme = \"solarized\"\n",
    );

    Settings::update_many(&p, &[("transfer.max_files".into(), "16".into())])
        .expect("the schema has the key");

    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(16)
    );
    assert_eq!(
        s.get("transfer.chunk_size_kb").and_then(|v| v.as_integer()),
        Some(8192),
        "a key the batch did not mention survives it"
    );
    assert_eq!(
        s.get_str("ui.theme"),
        Some("solarized"),
        "and so does an enum key"
    );
}

/// A refused value is a **per-key** fact: the row says "this value is not
/// allowed" and the person's other edits are still theirs. So the good pair is
/// written, the bad one is not, and the outcome for the bad one carries the CLI's
/// own sentence — not a re-worded copy.
#[test]
fn a_refused_value_does_not_take_the_others_with_it() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "16".into()),
            ("general.start_tab".into(), "chartreuse".into()),
        ],
    )
    .expect("a bad value is not a fault of the batch");

    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0], ValueOutcome::Accepted);
    let ValueOutcome::Refused(e) = &outcomes[1] else {
        panic!("the second value is not one of the enum's values: {outcomes:?}");
    };
    assert!(
        matches!(e, ConfigError::BadValue { key, .. } if key == "general.start_tab"),
        "the CLI's own error, carried whole: {e:?}"
    );
    assert!(
        e.to_string()
            .starts_with("<set>: `general.start_tab` = `chartreuse` is not allowed"),
        "the sentence is `ConfigError`'s `Display`, with the CLI's own placeholder: {e}"
    );

    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(16),
        "the accepted key is the person's edit and is kept"
    );
    assert_eq!(
        s.get_str("general.start_tab"),
        Some("browser"),
        "the refused key is not written: the file still holds the default"
    );
}

/// The two other refusals reach the outcome the same way: a value of the wrong
/// kind is `BadType` and a binding that is not a sequence is `BadGrammar`. One
/// outcome type, so the page has one thing to render.
#[test]
fn a_bad_type_and_a_bad_grammar_are_refused_the_same_way() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "lots".into()),
            ("terminal.quit_key".into(), "ctrl+".into()),
        ],
    )
    .expect("two bad values are not a fault of the batch");

    let refusals: Vec<&ConfigError> = outcomes
        .iter()
        .map(|o| match o {
            ValueOutcome::Refused(e) => e,
            other => panic!("expected a refusal, got {other:?}"),
        })
        .collect();
    assert!(
        matches!(refusals[0], ConfigError::BadType { key, .. } if key == "transfer.max_files"),
        "{:?}",
        refusals[0]
    );
    assert!(
        matches!(refusals[1], ConfigError::BadGrammar { key, .. } if key == "terminal.quit_key"),
        "{:?}",
        refusals[1]
    );
    assert!(
        !p.exists(),
        "every value was refused, so nothing was written"
    );
}

/// An unknown key is the **caller's** mistake, not a value problem: the page's rows
/// come from the schema, so an unknown key there is a bug, and a batch that wrote
/// half of itself because of a typo would be worse than one that wrote nothing. The
/// error is `update`'s own, before any touch of the disk.
#[test]
fn an_unknown_key_writes_nothing() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let e = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "16".into()),
            ("transfer.no_such_key".into(), "1".into()),
        ],
    )
    .unwrap_err();

    assert_eq!(
        e,
        ConfigError::UnknownKey {
            key: "transfer.no_such_key".into()
        }
    );
    assert!(!p.exists(), "not even created, when it did not exist");
    assert!(
        std::fs::read_dir(d.path()).unwrap().next().is_none(),
        "the batch left no file, no lock and no temporary file: {:?}",
        std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>()
    );

    // And on a file that does exist the bytes are untouched.
    let q = write_cfg(&d, "[transfer]\nmax_files = 4\n");
    let before = std::fs::read(&q).unwrap();
    Settings::update_many(
        &q,
        &[
            ("transfer.max_channels".into(), "8".into()),
            ("transfer.no_such_key".into(), "1".into()),
        ],
    )
    .unwrap_err();
    assert_eq!(std::fs::read(&q).unwrap(), before, "the file is untouched");
}

/// The clamp is reported, not silently applied: a page has to show the number it
/// used and the number the person typed, and it must not print to a terminal's
/// `stderr`. So the outcome carries both numbers and the file carries the bound.
/// Both numeric kinds are here: an `Int` and a bounded `Float` are clamped by the
/// same rule, so a batch of two must report two clamps.
#[test]
fn a_clamped_value_is_written_and_the_outcome_says_so() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "9999".into()),
            ("terminal.font_size".into(), "900".into()),
        ],
    )
    .expect("out of range is a clamp, not a refusal");

    assert_eq!(
        outcomes,
        vec![
            ValueOutcome::Clamped {
                asked: "9999".into(),
                used: "64".into(),
            },
            // The float's `used` keeps the point the schema's own
            // values carry (`terminal.font_size`'s default is `"10.0"`), so it is
            // the string a person reads in the file below and in the committed
            // row — one number, one spelling. The `Int` above stays `64`: the rule
            // is about floats.
            ValueOutcome::Clamped {
                asked: "900".into(),
                used: "96.0".into(),
            },
        ]
    );
    let s = Settings::load(&p).unwrap();
    assert_eq!(
        s.get("transfer.max_files").and_then(|v| v.as_integer()),
        Some(64),
        "the schema's own maximum is what is written"
    );
    assert_eq!(
        s.get_num("terminal.font_size"),
        Some(96.0),
        "the float's own maximum is what is written"
    );
}

/// "Change nothing" must not touch the disk: an empty batch returns an empty
/// outcome list, and it creates neither the directory, nor the lock, nor the file.
#[test]
fn an_empty_batch_is_a_no_op() {
    let d = tmp();
    // A directory that does not exist yet: `update_many` normally creates it
    // before taking the lock, so its absence is what proves nothing was touched.
    let p = d.path().join("not-created").join("settings.toml");

    let outcomes = Settings::update_many(&p, &[]).expect("an empty batch is not an error");

    assert!(outcomes.is_empty(), "{outcomes:?}");
    assert!(
        std::fs::read_dir(d.path()).unwrap().next().is_none(),
        "no directory, no lock and no file: {:?}",
        std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>()
    );
}

/// `check_value` is the **one** judgement of a value — no file, no write — and
/// these are its six answers. The page asks it while the person types, so a
/// verdict that needed a file would move the schema's rules into the caller.
#[test]
fn check_value_reports_the_schema_s_verdict_without_a_file() {
    assert_eq!(
        check_value("transfer.max_files", "16"),
        ValueOutcome::Accepted
    );
    assert_eq!(
        check_value("transfer.max_files", "9999"),
        ValueOutcome::Clamped {
            asked: "9999".into(),
            used: "64".into()
        }
    );
    // A bounded `Float` is the same verdict: the schema clamps it, so a view that
    // said `Accepted` would tell the row a value was taken as typed while the
    // writer stored a different number.
    assert_eq!(
        check_value("terminal.font_size", "900"),
        ValueOutcome::Clamped {
            asked: "900".into(),
            // The schema's spelling of the bound, and the file's: see
            // `clamp_float`.
            used: "96.0".into()
        }
    );
    assert_eq!(
        check_value("terminal.font_size", "20"),
        ValueOutcome::Accepted
    );
    assert!(matches!(
        check_value("transfer.no_such_key", "1"),
        ValueOutcome::Refused(ConfigError::UnknownKey { .. })
    ));
    assert!(matches!(
        check_value("transfer.max_files", "lots"),
        ValueOutcome::Refused(ConfigError::BadType { .. })
    ));
    assert!(matches!(
        check_value("general.start_tab", "chartreuse"),
        ValueOutcome::Refused(ConfigError::BadValue { .. })
    ));
    assert!(matches!(
        check_value("terminal.quit_key", "ctrl+"),
        ValueOutcome::Refused(ConfigError::BadGrammar { .. })
    ));
}

/// `update` is `update_many` with one pair — the same file, the same errors and the
/// same result as before the batch existed. The CLI's exit codes and sentences are
/// built on it, so a difference here would be a difference in the CLI.
#[test]
fn update_is_a_batch_of_one_pair() {
    let d = tmp();
    let one = d.path().join("one.toml");
    let many = d.path().join("many.toml");

    Settings::update(&one, "transfer.max_files", "16").expect("the schema has the key");
    let outcomes = Settings::update_many(&many, &[("transfer.max_files".into(), "16".into())])
        .expect("the schema has the key");
    assert_eq!(outcomes, vec![ValueOutcome::Accepted]);
    assert_eq!(
        std::fs::read_to_string(&one).unwrap(),
        std::fs::read_to_string(&many).unwrap(),
        "one pair through `update` writes the same bytes as through `update_many`"
    );

    let unknown = ConfigError::UnknownKey {
        key: "transfer.no_such_key".into(),
    };
    assert_eq!(
        Settings::update(&one, "transfer.no_such_key", "1").unwrap_err(),
        unknown
    );
    assert_eq!(
        Settings::update_many(&many, &[("transfer.no_such_key".into(), "1".into())]).unwrap_err(),
        unknown
    );

    let refused = Settings::update_many(&many, &[("transfer.max_files".into(), "lots".into())])
        .expect("a refused value is not a fault of the batch");
    let [ValueOutcome::Refused(e)] = refused.as_slice() else {
        panic!("one pair, one refusal: {refused:?}");
    };
    assert_eq!(
        Settings::update(&one, "transfer.max_files", "lots").unwrap_err(),
        *e
    );
}

/// A batch with **no** accepted value leaves the file exactly as it was, including
/// the file's absence. Writing an empty image here would be a write nobody asked
/// for.
#[test]
fn a_batch_of_refusals_leaves_the_file_alone() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(&p, &[("general.start_tab".into(), "chartreuse".into())])
        .expect("a bad value is not a fault of the batch");
    assert!(matches!(outcomes[0], ValueOutcome::Refused(_)));
    assert!(!p.exists(), "nothing was accepted, so nothing was written");
}

/// The batch answers **one outcome per pair, in the pairs' order**.
///
/// The sheet's transaction and the Settings page both read this answer back
/// by zipping the pairs with the outcomes — so a writer that answered once
/// for the whole batch, or answered out of order, would put a row's sentence
/// under another row's edit. The zip is the page's own shape, and this test
/// pins the shape the two fronts run.
#[test]
fn a_batch_answers_one_outcome_per_pair_in_the_pairs_order() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let outcomes = Settings::update_many(
        &p,
        &[
            ("transfer.max_files".into(), "16".into()),
            ("transfer.max_files".into(), "lots".into()),
            ("transfer.max_channels".into(), "12".into()),
        ],
    )
    .expect("a bad value is not a fault of the batch");

    assert_eq!(outcomes.len(), 3, "one answer per pair, not one per batch");
    assert_eq!(
        outcomes[0],
        ValueOutcome::Accepted,
        "the first pair's answer is first"
    );
    let ValueOutcome::Refused(e) = &outcomes[1] else {
        panic!("the second pair's answer is second and is its refusal: {outcomes:?}");
    };
    assert!(
        matches!(e, ConfigError::BadType { key, .. } if key == "transfer.max_files"),
        "the answer names the pair it answers: {e:?}"
    );
    assert_eq!(
        outcomes[2],
        ValueOutcome::Accepted,
        "the third pair's answer is third"
    );
}

/// The page bound is **not** a key of the schema any more.
///
/// `ui.settings_dialog_page` was the number of rows the old settings panel showed at
/// once.
#[test]
fn the_page_bound_is_not_a_key_of_the_schema() {
    assert!(
        emuterra_session::defaults::spec_for("ui.settings_dialog_page").is_none(),
        "the page bound is still in the schema"
    );
    assert_eq!(
        Settings::default()
            .set("ui.settings_dialog_page", "14")
            .unwrap_err(),
        ConfigError::UnknownKey {
            key: "ui.settings_dialog_page".into()
        }
    );
}

/// The schema holds **488** keys, and the generated reference lists every one.
///
/// ## Why the test counts instead of naming a list
///
/// A list of keys written here would be a second copy of the schema, and it would have
/// to be edited every time a key is added — which is the copy the reference itself
/// exists to avoid. The count is the claim, and the reference is the second half of it:
/// a key added to the schema and not to the reference fails **here**, and so does a key
/// in the reference that the schema does not have.
#[test]
fn the_schema_holds_488_keys_and_the_reference_lists_each_of_them() {
    let reference = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/guide/settings-reference.md"
    ))
    .expect("the generated settings reference is in the repository");
    let rows: Vec<&str> = reference
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("| `")?;
            let (key, _) = rest.split_once('`')?;
            Some(key)
        })
        .collect();

    // The number is written out, so that adding or removing a setting is a
    // deliberate change here as well.
    assert_eq!(
        SPECS.len(),
        488,
        "the schema holds {} keys; update this count together with the schema",
        SPECS.len()
    );
    assert_eq!(
        rows.len(),
        SPECS.len(),
        "the reference lists {} keys and the schema holds {}; regenerate it with \
         `python3 docs/guide/gen-settings-reference.py`",
        rows.len(),
        SPECS.len()
    );
    for spec in SPECS {
        assert!(
            rows.contains(&spec.key),
            "`{}` is in the schema and not in the reference; regenerate it with \
             `python3 docs/guide/gen-settings-reference.py`",
            spec.key
        );
    }
    assert!(
        !rows.contains(&"ui.settings_dialog_page"),
        "the reference still lists the key that left"
    );
}

/// The settings file has its own version because retired settings need
/// migrations; other session files remain at v1.
#[test]
fn settings_and_other_session_files_have_independent_versions() {
    assert_eq!(
        emuterra_session::defaults::SETTINGS_SCHEMA_VERSION,
        3,
        "settings use v3 after the retired key migrations"
    );
    assert_eq!(
        emuterra_session::defaults::SCHEMA_VERSION,
        1,
        "other session formats remain at v1"
    );
}

/// Read-back on Windows: a settings write through
/// `Settings::update` — the file that holds the secrets **references** —
/// carries the explicit owner-only DACL, whatever the directory grants.
/// The Unix half of the rule (`0600` at creation) is proved by the writer's
/// own tests in `crates/emuterra-fsutil`.
#[cfg(windows)]
#[test]
fn on_windows_the_settings_file_carries_the_owner_only_dacl() {
    let d = tmp();
    let p = write_cfg(&d, "[transfer]\nmax_files = 4\n");
    Settings::update(&p, "transfer.max_files", "9").expect("the update writes");
    emuterra_fsutil::check_owner_only(&p)
        .expect("settings.toml is owner-only whatever the directory grants");
}
