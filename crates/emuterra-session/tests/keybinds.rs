//! The binding table, against the schema and against the required actions.
//!
//! 1. every binding key of the schema is in the table;
//! 2. every row of the table names a key the schema has;
//! 3. no two actions with overlapping contexts share a key;
//! 4. every row name the table uses is listed in
//!    `tests/fixtures/keybindings.md`.
//!
//! The grammar of a binding's value is checked at the end of the file: a
//! sequence must hold a modifier or be a named key.

use emuterra_session::defaults::{Kind, SPECS};
use emuterra_session::keybinds::{
    action_of_key, binding_keys, bindings, conflicting_chord_prefix, conflicting_owner,
    format_sequence, is_sequence, parse_sequence, step_for, Capture, Captured, Context, Key,
    NamedKey, Source, KEYBINDINGS, NAMED_KEYS,
};
use emuterra_session::Settings;

/// The required actions and context menu items.
const FIXTURE: &str = include_str!("fixtures/keybindings.md");

/// The first cell of every row of the table that starts with `header`.
fn first_cells(header: &str) -> Vec<String> {
    let from = FIXTURE.find(header).expect("the fixture has the table");
    let rows: Vec<String> = FIXTURE[from..]
        .lines()
        .take_while(|l| l.starts_with('|'))
        .skip(2)
        .map(|l| l.split('|').nth(1).unwrap_or("").trim().replace("**", ""))
        .collect();
    assert!(rows.len() >= 15, "`{header}` gave only {} rows", rows.len());
    rows
}

#[test]
fn every_binding_key_of_the_schema_is_in_the_table() {
    for spec in SPECS {
        if !spec.key.ends_with("_key") || spec.kind != Kind::Str {
            continue;
        }
        let row = action_of_key(spec.key).unwrap_or_else(|| {
            panic!(
                "{key} is a binding key in the schema and is not in KEYBINDINGS — \
                 add the row, or take the key out of the schema",
                key = spec.key
            )
        });
        assert_eq!(
            row.key, spec.key,
            "the lookup found the wrong row for {}",
            spec.key
        );
    }
}

#[test]
fn the_table_has_every_binding_key_and_the_schema_has_no_other() {
    // The two halves of the same claim, so that a table with a row for a key
    // the schema does not have cannot pass by being a subset.
    let in_table: Vec<&str> = KEYBINDINGS.iter().map(|a| a.key).collect();
    let in_schema = binding_keys();
    let mut missing: Vec<&str> = in_schema
        .iter()
        .copied()
        .filter(|k| !in_table.contains(k))
        .collect();
    missing.sort_unstable();
    assert!(
        missing.is_empty(),
        "the schema's binding keys are not in the table: {missing:?}"
    );

    let mut extra: Vec<&str> = in_table
        .iter()
        .copied()
        .filter(|k| !in_schema.contains(k))
        .collect();
    extra.sort_unstable();
    assert!(
        extra.is_empty(),
        "the table names keys the schema does not have: {extra:?}"
    );
}

#[test]
fn every_table_row_names_a_key_the_schema_has() {
    for row in KEYBINDINGS {
        let spec = SPECS
            .iter()
            .find(|s| s.key == row.key)
            .unwrap_or_else(|| panic!("{} is not a key of the schema", row.key));
        assert_eq!(
            spec.kind,
            Kind::Str,
            "{} holds a sequence, so it has to be a string",
            row.key
        );
        assert!(
            !spec.default.is_empty(),
            "{} has no default sequence",
            row.key
        );
        assert!(!row.action.is_empty(), "{} has no action name", row.key);
    }
}

#[test]
fn no_two_actions_share_a_key() {
    // Two rules, and they are two rules because they are two different facts:
    //
    // * no two rows name the **same settings key** — that would be one action
    //   written down twice, and the second row would be unreachable;
    // * no two rows with **overlapping contexts** have the same default
    //   sequence — a key that two actions answer in the same place is a key
    //   nobody can rebind, because moving it moves both.
    //
    // Two actions in contexts that do **not** overlap may share a sequence:
    // a dialog's own key and the pane's key below it are two different keys
    // as far as the person at the keyboard is concerned.
    for (i, a) in KEYBINDINGS.iter().enumerate() {
        for b in KEYBINDINGS.iter().skip(i + 1) {
            assert_ne!(
                a.key, b.key,
                "{} and {} name the same settings key",
                a.action, b.action
            );
            let default_a = SPECS
                .iter()
                .find(|s| s.key == a.key)
                .map(|s| s.default)
                .unwrap_or_default();
            let default_b = SPECS
                .iter()
                .find(|s| s.key == b.key)
                .map(|s| s.default)
                .unwrap_or_default();
            if a.context.overlaps(b.context) {
                assert_ne!(
                    default_a,
                    default_b,
                    "{} and {} both answer {} and their contexts overlap ({} and {})",
                    a.action,
                    b.action,
                    default_a,
                    a.context.as_str(),
                    b.context.as_str()
                );
            }
        }
    }
}

#[test]
fn every_expected_row_is_a_row_of_the_table() {
    let rows = first_cells("| Action | Sequence |");
    let items = first_cells("| Item | Default key |");
    for row in KEYBINDINGS {
        // `None`: the action has no row in either list.
        let Some(plan_row) = row.plan_row else {
            continue;
        };
        assert!(
            rows.iter().any(|r| r == plan_row) || items.iter().any(|r| r == plan_row),
            "the row name `{plan_row}` of {} is in neither list: {rows:?} / {items:?}",
            row.action
        );
    }
}

#[test]
fn the_two_keys_are_in_the_files_context_and_overlap_only_global() {
    // The pane's **copy** and **paste** are new claims on `Ctrl+C` and
    // `Ctrl+V`, and they are claimed in the **`files`** context — which
    // overlaps **only** `global`.
    //
    // The point of the claim is the terminal: `Ctrl+C` in a terminal is the
    // child's SIGINT, and a pane's `Ctrl+C` must not take it away. A row in
    // the `pane` context would do exactly that, because `pane` and `files`
    // do not overlap.
    let copy = action_of_key("sftp.copy_selection_key").expect("the copy key is in the table");
    let paste = action_of_key("sftp.paste_key").expect("the paste key is in the table");
    assert_eq!(
        copy.context,
        Context::Files,
        "the copy is a pane's key, not the terminal's"
    );
    assert_eq!(
        paste.context,
        Context::Files,
        "the paste is a pane's key, not the terminal's"
    );

    // The overlap rule itself: `files` overlaps `global` and **nothing else**.
    for other in Context::ALL {
        let expected = other == Context::Global || other == Context::Files;
        assert_eq!(
            copy.context.overlaps(other),
            expected,
            "the files context and {} {}",
            other.as_str(),
            if expected {
                "overlap"
            } else {
                "do not overlap"
            }
        );
    }

    // And the terminal's own rows are not reachable from a pane.
    for row in KEYBINDINGS
        .iter()
        .filter(|row| row.context == Context::Pane)
    {
        assert!(
            !row.context.overlaps(Context::Files),
            "{} is the terminal's key and a pane must not take it",
            row.action
        );
    }

    let default_of = |key: &str| {
        SPECS
            .iter()
            .find(|spec| spec.key == key)
            .map(|spec| spec.default)
            .unwrap_or_default()
    };
    assert_eq!(default_of("sftp.copy_selection_key"), "ctrl+c");
    assert_eq!(default_of("sftp.paste_key"), "ctrl+v");
}

#[test]
fn the_rows_without_a_plan_row_are_the_quit_key_the_files_actions_and_the_palette() {
    // Named here so that the day somebody gives one of them a row, this test
    // says which action changed — and a row that is written out twice (once
    // in the table and once here) is the thing this file exists to prevent.
    let mut without: Vec<&str> = KEYBINDINGS
        .iter()
        .filter(|r| r.plan_row.is_none())
        .map(|r| r.action)
        .collect();
    without.sort_unstable();

    let mut expected: Vec<&str> = vec![
        "quit",
        "ai_palette",
        "command_palette",
        "copy_mode",
        "prev_prompt",
        "next_prompt",
        "new_window",
    ];
    expected.extend(
        KEYBINDINGS
            .iter()
            .filter(|r| r.context == Context::Files)
            .map(|r| r.action),
    );
    expected.sort_unstable();

    assert_eq!(
        without, expected,
        "the rows without a plan row are the quit key, the files actions and the palette"
    );
}

#[test]
fn the_palette_chord_is_the_bindings_and_the_invert_key_may_not_take_it() {
    // The palette is `global`, `global` overlaps `files`, and a chord two
    // features may both be given is a chord nobody can rebind. So the
    // palette's chord is the palette's, and the schema's own rule for
    // `sftp.invert_key` refuses it.
    let palette = action_of_key("ai.palette_key").expect("the palette has a row");
    assert_eq!(
        palette.context,
        Context::Global,
        "the palette is the window's"
    );
    assert_eq!(
        palette.plan_row, None,
        "the palette has no row in the key table"
    );

    let default = SPECS
        .iter()
        .find(|s| s.key == "ai.palette_key")
        .map(|s| s.default)
        .expect("the schema has the palette key");
    assert_eq!(default, "ctrl+shift+i", "the palette's default chord");

    let invert = SPECS
        .iter()
        .find(|s| s.key == "sftp.invert_key")
        .expect("the schema has the invert key");
    let grammar = invert.grammar.expect("the invert key is a binding");
    assert!(
        !grammar("ctrl+shift+i"),
        "the invert key may not take the palette's chord"
    );
    assert!(
        grammar("ctrl+i"),
        "the invert key's own default is still a sequence it may hold"
    );
}

#[test]
fn the_files_context_overlaps_only_global() {
    // The browser's keys are bindings in a context of their own, "so a key in
    // a pane never fights the terminal's".
    //
    // So `files` overlaps **only** `global`: a file pane is a place of its
    // own — the terminal under it is not reachable while the pane has the
    // keyboard, and the window's own keys are the window's. It overlaps
    // **itself**, because two rows of the files table that share a sequence
    // are a key nobody can rebind.
    assert!(Context::Files.overlaps(Context::Global));
    assert!(Context::Global.overlaps(Context::Files));
    assert!(Context::Files.overlaps(Context::Files));

    for other in [Context::Window, Context::Pane, Context::Dialog] {
        assert!(
            !Context::Files.overlaps(other),
            "files must not overlap {other:?}"
        );
        assert!(
            !other.overlaps(Context::Files),
            "{other:?} must not overlap files"
        );
    }
}

#[test]
fn a_binding_the_person_moved_says_where_it_came_from() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");

    // Nothing written down: every binding is the schema's own.
    let settings = Settings::load(&path).expect("a missing file is the defaults");
    let rows = bindings(&settings, Some(&path));
    assert_eq!(rows.len(), KEYBINDINGS.len());
    for row in &rows {
        assert_eq!(
            row.source,
            Source::Default,
            "{} was not written down, so it is the default",
            row.action
        );
        assert_eq!(row.sequence, row.default, "{} is the default", row.action);
    }

    // One moved: the file says so, and the row says so.
    //
    // The value has to be one the schema **allows**: every `*_key` is a
    // constrained enum (`Spec::allowed`), so a sequence outside the list is
    // refused by the schema and the default is used instead. That is a fact
    // about the schema and not about this table — and it is why the sequence
    // moved here is `ctrl+shift+k`, the other value `ui.session_browser_key`
    // accepts.
    std::fs::write(&path, "[ui]\nsession_browser_key = \"ctrl+shift+k\"\n")
        .expect("the file is written");
    let settings = Settings::load(&path).expect("the file parses");
    let rows = bindings(&settings, Some(&path));
    let moved = rows
        .iter()
        .find(|r| r.action == "session_browser")
        .expect("the session browser key is in the table");
    assert_eq!(moved.sequence, "ctrl+shift+k", "the person's own sequence");
    assert_eq!(moved.default, "ctrl+shift+s", "and the default beside it");
    assert_eq!(moved.source, Source::Settings, "and where it came from");

    // The others did not move.
    for row in &rows {
        if row.action == "session_browser" {
            continue;
        }
        assert_eq!(
            row.source,
            Source::Default,
            "{} was not written down",
            row.action
        );
    }
}

#[test]
fn the_source_is_a_fact_about_the_file_and_not_about_the_value() {
    // A person who wrote the default down has still written it down: the
    // source says "the file names this key", not "the value differs from the
    // default". The two questions are different, and only the first one can be
    // answered from the file.
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[ui]\nhelp_key = \"f1\"\n").expect("the file is written");
    let settings = Settings::load(&path).expect("the file parses");
    let rows = bindings(&settings, Some(&path));
    let help = rows
        .iter()
        .find(|r| r.action == "help")
        .expect("the help key is in the table");
    assert_eq!(help.sequence, "f1");
    assert_eq!(help.default, "f1");
    assert_eq!(
        help.source,
        Source::Settings,
        "the file names the key, so the source is the settings"
    );
}

#[test]
fn the_contexts_in_use_today_are_four_of_the_five() {
    let mut used: Vec<&str> = KEYBINDINGS
        .iter()
        .map(|r| r.context.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    used.sort_unstable();
    assert_eq!(
        used,
        vec!["files", "global", "pane", "window"],
        "the contexts in use today are four of the five; `dialog` has no action yet"
    );
    assert_eq!(
        Context::ALL.len(),
        5,
        "the four base contexts and the files one"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The grammar
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_sequence_parses_and_prints_back() {
    // The grammar is **round-trippable**: what it reads is what it writes, so a
    // value that came out of `format_sequence` is a value the grammar holds
    // again. A grammar that could not write back what it reads would be a
    // grammar the settings page could not use.
    for text in [
        "ctrl+shift+f",
        "ctrl+q",
        "f12",
        "ctrl+plus",
        "ctrl+minus",
        "ctrl+0",
        "ctrl+shift+tab",
        "ctrl+shift+home",
        "ctrl+shift+end",
        "delete",
        "backspace",
        "alt+enter",
        "ctrl+k t",
    ] {
        let sequence = parse_sequence(text).unwrap_or_else(|| panic!("{text} is a sequence"));
        assert_eq!(
            format_sequence(&sequence),
            text,
            "{text} did not print back as itself"
        );
    }
}

#[test]
fn a_step_may_be_written_with_spaces_around_its_plus() {
    // A space is a **step separator** only when neither of its neighbours is a
    // `+` — so `ctrl+k t` is a chord and `ctrl + shift + t` is one step. The
    // window's own parser has always accepted the spaced spelling, and the
    // delegation kept it: the window's binding tests stay green without being
    // rewritten.
    let spaced = parse_sequence(" ctrl + shift + t ").expect("the spaced spelling parses");
    let tight = parse_sequence("ctrl+shift+t").expect("the tight spelling parses");
    assert_eq!(spaced, tight, "the two spellings are one sequence");
    assert_eq!(spaced.len(), 1, "and it is one step, not a chord");

    let chord = parse_sequence("ctrl+k t").expect("a chord is a sequence");
    assert_eq!(chord.len(), 2, "the space between two steps is a separator");
}

#[test]
fn three_steps_are_refused() {
    // A third step is not a sequence this build can read, and a grammar that
    // accepted one would let a person write a binding the window can never
    // fire.
    assert!(is_sequence("ctrl+k t"), "two steps are a chord");
    assert!(
        !is_sequence("ctrl+k t x"),
        "three steps are more than the two levels allowed"
    );
    assert!(!is_sequence("a b c d"), "four steps are refused as well");
}

#[test]
fn a_bare_letter_is_refused() {
    // A bare letter would **eat a character of the line a person is typing** —
    // the same reason the plan does not take `Ctrl+P` for the quick connect.
    for text in ["q", "a", "z", "1", "/"] {
        assert!(!is_sequence(text), "{text} is a bare letter and is refused");
    }
    // With a modifier it is a sequence.
    assert!(is_sequence("ctrl+q"));
    assert!(is_sequence("alt+1"));
}

#[test]
fn a_password_is_refused() {
    // **The security property.** A binding key is the one named exception in
    // `no_string_setting_can_hold_a_secret`, and the reason it can be is that a
    // sequence **cannot spell a secret**: a value must hold a modifier's name
    // or be a named key, and none of these is either.
    for text in [
        "hunter2",
        "secret",
        "correct horse battery staple",
        "my password",
        "P@ssw0rd",
    ] {
        assert!(
            !is_sequence(text),
            "{text} is not a sequence and must be refused"
        );
    }
}

#[test]
fn a_named_key_needs_no_modifier() {
    // A **named** key is a key of its own: `f12` is the key labelled `F12`, and
    // a person who presses it presses it and nothing else.
    for text in [
        "f1",
        "f12",
        "home",
        "end",
        "delete",
        "backspace",
        "insert",
        "escape",
        "space",
    ] {
        assert!(
            is_sequence(text),
            "{text} is a named key and needs no modifier"
        );
    }
    // And the named keys are a fixed list — `f13` has no encoding.
    assert!(!is_sequence("f13"));
    assert!(!is_sequence("f0"));
    assert!(
        !is_sequence("esc"),
        "only the grammar's own key names are accepted"
    );
}

#[test]
fn a_chord_is_two_space_separated_steps() {
    // A chord is written `ctrl+k t` — space-separated, the way a TOML value
    // already writes a list, and not with a punctuation character that would
    // have to be escaped in the file.
    let sequence = parse_sequence("ctrl+k t").expect("a chord is a sequence");
    assert_eq!(sequence.len(), 2, "a chord has two steps");
    assert!(sequence.steps[0].ctrl, "the first step holds the modifier");
    assert_eq!(sequence.steps[0].key, Key::Char('k'));
    // The **second** step is a bare letter, and that is allowed: the rule is
    // about the **sequence**, not about every step.
    assert_eq!(sequence.steps[1].key, Key::Char('t'));
    assert!(!sequence.steps[1].has_modifier());
    assert_eq!(format_sequence(&sequence), "ctrl+k t");
}

#[test]
fn a_step_with_no_key_or_two_keys_is_refused() {
    // A dangling modifier (`ctrl+`), two keys (`q+a`), an unknown modifier
    // (`hyper+q`) and a modifier given twice (`ctrl+ctrl+q`) are all refused —
    // a binding this build cannot read exactly is a configuration error, and
    // inventing a plausible reading of it is how a quit shortcut ends up on the
    // wrong key.
    for text in [
        "",
        "ctrl+",
        "+q",
        "q+a",
        "hyper+q",
        "ctrl+ctrl+q",
        "ctrl+nonsense",
        "f99",
        "ctrl++",
    ] {
        assert!(!is_sequence(text), "{text} is not a sequence");
    }
}

#[test]
fn the_named_keys_are_the_names_the_enum_knows() {
    // `NAMED_KEYS` and `NamedKey::ALL` are **two** spellings of one list, and a
    // list that is written twice is a list that rots. This is the test that
    // says they are the same.
    let names: Vec<&str> = NamedKey::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(
        names,
        NAMED_KEYS.to_vec(),
        "the enum and the list are not the same list"
    );
    for name in NAMED_KEYS {
        assert!(
            NamedKey::from_name(name).is_some(),
            "{name} is in the list and not in the enum"
        );
    }
    // And the list is fixed, plus the one name the **window prints**
    // (`backtab`) — thirty names: twelve function keys and eighteen others.
    // `f13` is not one of them.
    assert_eq!(NAMED_KEYS.len(), 30, "the list of named keys");
}

#[test]
fn every_default_sequence_of_the_schema_is_a_sequence() {
    // The walk is over `SPECS` and not over a list written out here, so a key
    // added tomorrow is checked the day it is added.
    let mut seen = 0;
    for spec in SPECS {
        if !spec.key.ends_with("_key") || spec.kind != Kind::Str {
            continue;
        }
        seen += 1;
        assert!(
            is_sequence(spec.default),
            "{}'s default `{}` is not a sequence the grammar holds",
            spec.key,
            spec.default
        );
    }
    assert_eq!(seen, 67, "the schema has sixty-seven binding keys");
}

#[test]
fn the_table_and_the_schema_agree_on_the_binding_keys() {
    // Two halves of one claim, so that a table that is a **subset** of the
    // schema cannot pass by being short.
    let in_table: Vec<&str> = KEYBINDINGS.iter().map(|r| r.key).collect();
    let in_schema = binding_keys();
    assert_eq!(
        in_table.len(),
        67,
        "the table has {} rows and the schema has {} binding keys",
        in_table.len(),
        in_schema.len()
    );
    for key in &in_schema {
        assert!(
            in_table.contains(key),
            "{key} is a binding key of the schema and is not in the table"
        );
    }
    for key in &in_table {
        assert!(
            in_schema.contains(key),
            "{key} is in the table and is not a binding key of the schema"
        );
    }
}

#[test]
fn every_binding_key_is_validated_by_the_grammar_and_not_by_a_list() {
    // The binding keys stop being constrained enums. A key that is still a list
    // is a key the schema refuses a person who presses a sequence the author
    // did not think of.
    //
    // The exception is *checked* here, not merely skipped.
    for spec in SPECS {
        if !spec.key.ends_with("_key") || spec.kind != Kind::Str {
            continue;
        }
        if spec.key == "ai.palette_key" {
            let allowed = spec
                .allowed
                .expect("the palette's key is a constrained enum");
            assert_eq!(
                allowed,
                &["ctrl+shift+i", "ctrl+alt+i"],
                "the palette's key holds these two chords"
            );
            assert_eq!(spec.default, "ctrl+shift+i", "and the default chord");
            continue;
        }
        assert!(
            spec.grammar.is_some(),
            "{} is not validated by the grammar",
            spec.key
        );
        assert!(
            spec.allowed.is_none(),
            "{} is still a list of values",
            spec.key
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The shared capture machine
// ─────────────────────────────────────────────────────────────────────────────

/// A step the machine can hand back: the press's modifiers and the key's name.
fn step(ctrl: bool, shift: bool, alt: bool, name: &str) -> emuterra_session::keybinds::Step {
    step_for(ctrl, shift, alt, name).unwrap_or_else(|| panic!("`{name}` builds a step"))
}

#[test]
fn the_press_step_is_spelled_with_alt_and_round_trips() {
    // **AC-6 and AC-7**, at the machine's own door. `alt` is spelled (the panel's
    // old `step_of` dropped it, and an Alt combination was unrecordable), and
    // every step `step_for` builds prints itself back through `Step::name` as a
    // sequence `parse_sequence` reads to the **same** step — the spelling is the
    // grammar's, not a second table of `plus` / `space` / case rules.
    for (s, want) in [
        (step(true, false, false, "f"), "ctrl+f"),
        (step(true, true, true, "q"), "ctrl+shift+alt+q"),
        (step(false, false, true, "f"), "alt+f"),
        (step(true, false, false, "plus"), "ctrl+plus"),
        (step(true, false, false, "space"), "ctrl+space"),
        (step(true, false, false, "A"), "ctrl+a"),
        (step(true, false, false, "f12"), "ctrl+f12"),
        (step(true, true, false, "backtab"), "ctrl+shift+backtab"),
    ] {
        assert_eq!(s.name(), want, "{want} is spelled by the grammar");
        let sequence = parse_sequence(want).unwrap_or_else(|| panic!("{want} parses back"));
        assert_eq!(sequence.steps, vec![s], "and parses to the very same step");
    }
    // The **case fold** is the grammar's: a press of `A` builds `Char('a')`.
    assert_eq!(step(true, false, false, "A"), step(true, false, false, "a"));
    // A bare letter's spelling is a step, and the **sequence** door refuses it
    // (F9 — the refusal comes when the value is offered, from `is_sequence`).
    assert_eq!(step(false, false, false, "a").name(), "a");
    assert!(!is_sequence("a"), "a bare letter is not a sequence");
    // `Alt+F` is a sequence the schema holds.
    assert!(is_sequence(&step(false, false, true, "f").name()));
    // A name the grammar does not hold builds no step: the `f0` sentinel (the
    // key the window cannot name) and a stray word.
    assert!(step_for(false, false, false, "f0").is_none());
    assert!(step_for(false, false, false, "menu").is_none());
}

#[test]
fn the_capture_spells_everything_it_produces_as_a_sequence_of_the_grammar() {
    // The machine's promise is the **round trip**: every `Captured::Done` value,
    // spelled by `format_sequence`, parses back to the very steps the presses
    // built. *Mutation guard (F8):* spell `+` as `+` and the chord `ctrl+plus`
    // no longer parses — this fails.
    let timeout = std::time::Duration::from_millis(1000);
    let now = std::time::Instant::now();
    let presses = [
        step(true, false, false, "k"),
        step(false, false, true, "t"),
        step(true, true, false, "space"),
    ];
    let mut capture = Capture::armed(timeout);
    let mut done = Vec::new();
    for (i, press) in presses.iter().enumerate() {
        if let Captured::Done(sequence) = capture.press(
            *press,
            now + std::time::Duration::from_millis(400 * i as u64),
        ) {
            done.push(sequence);
        }
    }
    // `k` completes the chord `ctrl+k alt+t`; `space` starts the next one.
    assert_eq!(done.len(), 1, "the second press completes the chord");
    let spelled = format_sequence(&done[0]);
    assert_eq!(spelled, "ctrl+k alt+t");
    assert_eq!(
        parse_sequence(&spelled).expect("the value parses"),
        done[0],
        "and parses back to the same sequence"
    );
}

#[test]
fn a_repeat_of_the_pending_step_leaves_the_capture_pending() {
    // **AC-12** (the analysis' F2): the window does not filter auto-repeat, so
    // the machine owns the rule — a step **equal** to the pending first step is
    // dropped, the capture keeps waiting and the **deadline is unchanged**. A
    // *different* second step completes the chord.
    let timeout = std::time::Duration::from_millis(1000);
    let now = std::time::Instant::now();
    let mut capture = Capture::armed(timeout);
    assert_eq!(
        capture.press(step(true, false, false, "k"), now),
        Captured::Pending
    );
    for i in 1..5 {
        assert_eq!(
            capture.press(
                step(true, false, false, "k"),
                now + std::time::Duration::from_millis(200 * i)
            ),
            Captured::Pending,
            "a repeat is dropped and never the chord's second step"
        );
    }
    // The deadline the **first** press set still holds: at 1.2 s the step
    // expires as the whole sequence, repeats notwithstanding.
    assert_eq!(
        capture.expire(now + std::time::Duration::from_millis(1200)),
        Some(parse_sequence("ctrl+k").expect("ctrl+k is a sequence")),
        "repeats did not move the deadline"
    );
    // A different second step **within** the timeout completes the chord.
    let mut capture = Capture::armed(timeout);
    assert_eq!(
        capture.press(step(true, false, false, "k"), now),
        Captured::Pending
    );
    assert_eq!(
        capture.press(
            step(false, false, false, "t"),
            now + std::time::Duration::from_millis(300)
        ),
        Captured::Done(parse_sequence("ctrl+k t").expect("the chord parses"))
    );
}

#[test]
fn esc_cancels_the_capture_and_is_never_recorded() {
    // The panel's rule, carried by the shared machine so the two doors cannot
    // disagree. `escape` is a legal named key of the grammar — the **manual
    // route** (typing it into the field) is how it stays assignable.
    let timeout = std::time::Duration::from_millis(1000);
    let now = std::time::Instant::now();
    let mut capture = Capture::armed(timeout);
    assert_eq!(
        capture.press(step(false, false, false, "escape"), now),
        Captured::Cancelled
    );
    // Even as a chord's second step: `ctrl+k` then `escape` cancels, it does
    // not complete `ctrl+k escape`.
    let mut capture = Capture::armed(timeout);
    assert_eq!(
        capture.press(step(true, false, false, "k"), now),
        Captured::Pending
    );
    assert_eq!(
        capture.press(step(true, false, false, "escape"), now),
        Captured::Cancelled
    );
    assert_eq!(capture.pending_step(), None, "nothing is left pending");
    assert_eq!(
        capture.expire(now + std::time::Duration::from_millis(2000)),
        None,
        "and the cancelled capture produces no value at all"
    );
}

#[test]
fn the_timeout_drops_the_prefix() {
    // A first step nobody completed is the whole sequence (the panel's rule,
    // `keyboard.chord_timeout_ms` — no new schema key).
    let timeout = std::time::Duration::from_millis(1000);
    let now = std::time::Instant::now();
    let mut capture = Capture::armed(timeout);
    assert_eq!(
        capture.press(step(true, true, false, "q"), now),
        Captured::Pending
    );
    assert_eq!(
        capture.expire(now + std::time::Duration::from_millis(500)),
        None,
        "inside the timeout the chord still waits"
    );
    assert_eq!(
        capture.expire(now + std::time::Duration::from_millis(1001)),
        Some(parse_sequence("ctrl+shift+q").expect("the prefix is a sequence"))
    );
    assert_eq!(
        capture.expire(now + std::time::Duration::from_millis(2000)),
        None,
        "once"
    );
}

#[test]
fn the_surfaces_own_keys_are_ignored_and_keep_the_capture_listening() {
    // `Enter`, `Tab` and `BackTab` belong to the surface that armed the capture
    // (the grammar holds them, so the **manual route** can still bind them —
    // AC-14), and a pure modifier press never reaches the machine at all: the
    // window's conversion gives no step for the `F(0)` sentinel (AC-11).
    let timeout = std::time::Duration::from_millis(1000);
    let now = std::time::Instant::now();
    let mut capture = Capture::armed(timeout);
    for name in ["enter", "tab", "backtab"] {
        assert_eq!(
            capture.press(step(false, false, false, name), now),
            Captured::Ignored,
            "{name} is the surface's own"
        );
    }
    assert_eq!(
        capture.pending_step(),
        None,
        "and none of them became a step"
    );
    // Still listening: the next real press is the chord's first step.
    assert_eq!(
        capture.press(step(true, false, false, "k"), now),
        Captured::Pending
    );
}

#[test]
fn the_chord_prefix_rule_refuses_a_chord_whose_first_step_another_action_holds() {
    // **AC-15**, the load's rule as a pure answer (the analysis' F5): the
    // identical-sequence rule (`conflicting_owner`) does **not** see it — a
    // chord is never identical to a one-press binding.
    let settings = Settings::default();
    let table = bindings(&settings, None);
    // At the shipped defaults `quit` holds `ctrl+q` as a whole binding.
    let refused = conflicting_chord_prefix(&table, "close_tab", "ctrl+q t");
    assert_eq!(
        refused,
        Some("quit"),
        "the prefix belongs to quit as a whole binding"
    );
    // The identical-sequence rule does **not** catch it — the union is what the
    // capture asks (F5's guard: keep only `conflicting_owner` and AC-15 is red).
    assert_eq!(
        conflicting_owner(&table, "close_tab", "ctrl+q t"),
        None,
        "the old rule alone would let the chord through"
    );
    // A single binding that collides is caught by `conflicting_owner`…
    assert_eq!(
        conflicting_owner(&table, "close_tab", "ctrl+q"),
        Some("quit")
    );
    // …and the prefix rule is **silent** for a single (only chords pay it).
    assert_eq!(
        conflicting_chord_prefix(&table, "close_tab", "ctrl+q"),
        None
    );
    // Re-recording an action's **own** whole binding as a chord's prefix is
    // not the other-action rule this function answers: `quit` from `ctrl+q`
    // to `ctrl+q t` names no *other* holder at the shipped defaults.
    assert_eq!(conflicting_chord_prefix(&table, "quit", "ctrl+q t"), None);
}

/// Every grammar key of the schema is **named by its own rule**, and the sequence keys keep the sentence they
/// have always printed: `defaults::grammar_rule` answers by the function
/// pointer, so a colour key's refusal and a colour key's dump row say
/// `colour::COLOUR_RULE`, and every binding key — the rule alone and the one
/// rule with an exclusion — still says `keybinds::SEQUENCE_RULE`.
#[test]
fn each_grammar_key_is_named_by_its_own_rule() {
    use emuterra_session::colour::{is_colour, COLOUR_RULE};
    use emuterra_session::defaults::{grammar_rule, SPECS};
    use emuterra_session::keybinds::SEQUENCE_RULE;

    let mut colour_keys = 0;
    let mut sequence_keys = 0;
    let colour_grammar: fn(&str) -> bool = is_colour;
    for spec in SPECS {
        let Some(grammar) = spec.grammar else {
            continue;
        };
        if std::ptr::fn_addr_eq(grammar, colour_grammar) {
            colour_keys += 1;
            assert_eq!(
                grammar_rule(grammar),
                COLOUR_RULE,
                "`{}` is a colour key and the schema names it by another rule",
                spec.key
            );
            assert!(
                !grammar_rule(grammar).contains(SEQUENCE_RULE),
                "`{}`'s rule sentence speaks of sequences",
                spec.key
            );
        } else {
            sequence_keys += 1;
            assert_eq!(
                grammar_rule(grammar),
                SEQUENCE_RULE,
                "`{}` is a binding key and its sentence moved",
                spec.key
            );
        }
    }
    assert_eq!(colour_keys, 22, "the grammar was put on the 22 colour keys");
    assert!(
        sequence_keys >= 56,
        "the binding keys keep their grammar: {sequence_keys}"
    );

    // The refusal carries the rule **named**: a bad binding still reads as a
    // sequence refusal, and a bad colour reads as a colour refusal (the
    // mutation is the hardcoded `SEQUENCE_RULE` in `coerce` coming back).
    use emuterra_session::{check_value, ValueOutcome};
    let binding = match check_value("terminal.quit_key", "hunter2") {
        ValueOutcome::Refused(why) => why.to_string(),
        other => panic!("`hunter2` as a binding answered {other:?}"),
    };
    assert!(binding.contains(SEQUENCE_RULE), "{binding}");
    let colour = match check_value("ui.accent", "hunter2") {
        ValueOutcome::Refused(why) => why.to_string(),
        other => panic!("`hunter2` as a colour answered {other:?}"),
    };
    assert!(
        colour.contains(COLOUR_RULE) && !colour.contains(SEQUENCE_RULE),
        "{colour}"
    );
}
