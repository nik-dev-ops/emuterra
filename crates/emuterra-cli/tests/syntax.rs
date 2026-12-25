//! `emt syntax ls | import | export`.
//!
//! ## What is proved here
//!
//! Three claims, each about **bytes on disk** rather than about a function:
//!
//! 1. `ls` says what is there, and says so about a **broken** file;
//! 2. `import` writes a definition into a slot — and writes **nothing** when
//!    the file does not parse;
//!
//! ## How the commands are tested
//!
//! Through the **rows** they compute and the **files** they write. The
//! listing is a function (`cmd_syntax::rows`) rather than a print, so a test
//! can read the list — and "the list holds `none` and the eight slots" is a
//! claim about bytes, and a claim about bytes cannot be checked by a test that
//! cannot see them.
//!
//! The commands themselves print to the process's stdout, which a Rust test
//! cannot capture; what is checked beside them is the **file on disk**, which
//! is the thing a person uses.

use std::path::PathBuf;

use emuterra_cli::{cmd_syntax, Ctx};

/// A context whose settings file is in a temporary directory.
///
/// The **settings file** is the anchor: the syntax directory is beside it, so
/// a test that puts the settings in a temporary directory gets a temporary
/// syntax directory and touches nothing of the machine's.
fn a_ctx(dir: &std::path::Path) -> Ctx {
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: Some(dir.join("settings.toml")),
        bookmarks_path: Some(dir.join("bookmarks.toml")),
        vault_path: Some(dir.join("vault.dat")),
        ..Default::default()
    }
}

/// The syntax directory of a context.
fn syntax_dir(dir: &std::path::Path) -> PathBuf {
    emuterra_session::paths::syntax_dir_beside(&dir.join("settings.toml"))
}

/// A `.msyn` file that parses.
fn a_definition() -> String {
    let mut def = emuterra_termcore::syntax::SyntaxDef::new("My logs");
    def.add(emuterra_termcore::syntax::Slot::Red, "error");
    def.add(emuterra_termcore::syntax::Slot::Green, "ok");
    emuterra_termcore::syntax::presets::write_msyn(&def).expect("it writes")
}

#[test]
fn ls_says_what_is_there_and_says_so_about_a_broken_file() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());

    // Nothing yet: the eight slots are there and empty.
    let code = cmd_syntax::ls(&ctx);
    assert_eq!(code, 0, "listing an empty directory is not a failure");

    // The **rows** are computed, so the list can be checked: `none` is a name
    // `terminal.syntax` accepts, and it is first.
    let rows = cmd_syntax::rows(&syntax_dir(dir.path()));
    let names: Vec<&str> = rows.iter().map(|r| r.name).collect();
    assert_eq!(
        names,
        vec![
            "none",
            "standard",
            "unix-shell",
            "cisco",
            "perl",
            "sql",
            "custom-1",
            "custom-2",
            "custom-3",
            "custom-4",
            "custom-5",
            "custom-6",
            "custom-7",
            "custom-8"
        ],
        "the list is `none`, the five presets and the eight user slots — and nothing else"
    );

    // A file that does not parse is **reported**, not hidden: "the
    // highlighting does nothing" is the one symptom a person cannot diagnose.
    let syntax = syntax_dir(dir.path());
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    std::fs::write(
        syntax.join("custom-1.msyn"),
        "Name=Broken\nUseRegex=maybe\n",
    )
    .expect("the file is written");
    let code = cmd_syntax::ls(&ctx);
    assert_eq!(code, 0);
    let rows = cmd_syntax::rows(&syntax);
    let broken = rows
        .iter()
        .find(|r| r.name == "custom-1")
        .expect("the slot is in the list");
    // The **label** is the definition's own name — and a definition that does
    // not load has **no** name to show, so the column is empty and the **fault**
    // is beside it rather than inside it.
    assert_eq!(
        broken.label, "",
        "a definition that does not load has no name to show"
    );
    let problem = broken
        .problem
        .as_deref()
        .expect("the broken file is reported");
    assert!(
        problem.contains("UseRegex"),
        "the reason names the key: {problem}"
    );
    // And the **file** is still where it was.
    assert!(
        syntax.join("custom-1.msyn").is_file(),
        "the broken file is still where it was"
    );
}

#[test]
fn import_writes_the_definition_into_the_first_empty_slot() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let source = dir.path().join("mine.msyn");
    std::fs::write(&source, a_definition()).expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, None);
    assert_eq!(code, 0, "the import failed");

    let syntax = syntax_dir(dir.path());
    let target = syntax.join("custom-1.msyn");
    assert!(target.is_file(), "the definition was not written");
    assert_eq!(
        std::fs::read_to_string(&target).expect("readable"),
        a_definition()
    );
    // And it is a definition this build can use.
    let def = emuterra_termcore::syntax::custom::load(&syntax, "custom-1").expect("it loads");
    assert_eq!(def.name, "My logs");
    assert_eq!(
        def.slots[emuterra_termcore::syntax::Slot::Red.index()],
        vec!["error".to_string()]
    );
}

#[test]
fn import_writes_nothing_when_the_file_does_not_parse() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let source = dir.path().join("broken.msyn");
    std::fs::write(&source, "Name=Broken\nUseRegex=maybe\n").expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, None);
    assert_eq!(code, 2, "a file that does not parse is a usage fault");
    let syntax = syntax_dir(dir.path());
    assert!(
        !syntax.join("custom-1.msyn").exists(),
        "a broken import wrote a file anyway"
    );
}

#[test]
fn import_refuses_a_slot_that_is_not_one_of_the_eight() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let source = dir.path().join("mine.msyn");
    std::fs::write(&source, a_definition()).expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, Some("custom-9"));
    assert_eq!(code, 2, "`custom-9` is not one of the eight");
    assert!(
        !syntax_dir(dir.path()).join("custom-1.msyn").exists(),
        "the refused import wrote a file anyway"
    );
}

#[test]
fn export_writes_a_file_that_reads_back_as_the_same_definition() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let target = dir.path().join("out.msyn");

    // A **built-in** preset first: it is the one a person shares.
    let code = cmd_syntax::export(&ctx, "standard", &target);
    assert_eq!(code, 0);
    let text = std::fs::read_to_string(&target).expect("readable");
    let def = emuterra_termcore::syntax::presets::parse_msyn(&text).expect("it parses");
    let built_in = emuterra_termcore::syntax::presets::preset("standard").expect("the preset");
    assert_eq!(def, built_in, "the exported file is not the preset");

    // And a **user** definition, exported and read back.
    let source = dir.path().join("mine.msyn");
    std::fs::write(&source, a_definition()).expect("the file is written");
    assert_eq!(cmd_syntax::import(&ctx, &source, None), 0);
    let out = dir.path().join("mine-out.msyn");
    assert_eq!(cmd_syntax::export(&ctx, "custom-1", &out), 0);
    let def = emuterra_termcore::syntax::presets::parse_msyn(
        &std::fs::read_to_string(&out).expect("readable"),
    )
    .expect("it parses");
    assert_eq!(def.name, "My logs");
}

#[test]
fn export_refuses_a_name_that_is_not_a_definition() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let target = dir.path().join("out.msyn");
    let code = cmd_syntax::export(&ctx, "no-such-definition", &target);
    assert_eq!(code, 2, "a name that is not a definition is a usage fault");
    assert!(!target.exists(), "the refused export wrote a file anyway");
}

#[test]
fn export_of_an_empty_slot_says_that_there_is_nothing_there() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let target = dir.path().join("out.msyn");
    let code = cmd_syntax::export(&ctx, "custom-1", &target);
    assert_eq!(code, 5, "an empty slot is a not-found");
    assert!(!target.exists(), "the export wrote a file anyway");
}

/// The eight slots, all **taken**.
fn fill_every_slot(dir: &std::path::Path) {
    let syntax = syntax_dir(dir);
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    for name in emuterra_termcore::syntax::custom::CUSTOM_NAMES {
        std::fs::write(syntax.join(format!("{name}.msyn")), a_definition())
            .expect("the file is written");
    }
}

#[test]
fn import_refuses_when_all_eight_slots_are_taken() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    fill_every_slot(dir.path());
    let source = dir.path().join("mine.msyn");
    std::fs::write(&source, a_definition()).expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, None);
    assert_eq!(
        code, 2,
        "eight definitions are in use and nobody named a slot: the import is refused"
    );
    // **Nothing** was overwritten: the command that would have destroyed
    // `custom-1` did not run.
    let syntax = syntax_dir(dir.path());
    assert_eq!(
        std::fs::read_to_string(syntax.join("custom-1.msyn")).expect("readable"),
        a_definition(),
        "the refused import overwrote a definition anyway"
    );
}

#[test]
fn import_into_a_named_slot_replaces_it_and_says_so() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    fill_every_slot(dir.path());
    let source = dir.path().join("mine.msyn");
    let mut other = emuterra_termcore::syntax::SyntaxDef::new("Another");
    other.add(emuterra_termcore::syntax::Slot::Red, "boom");
    std::fs::write(
        &source,
        emuterra_termcore::syntax::presets::write_msyn(&other).expect("it writes"),
    )
    .expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, Some("custom-3"));
    assert_eq!(
        code, 0,
        "a named slot is how a person says 'replace this one'"
    );
    let syntax = syntax_dir(dir.path());
    assert_eq!(
        std::fs::read_to_string(syntax.join("custom-3.msyn")).expect("readable"),
        std::fs::read_to_string(&source).expect("readable"),
        "the named slot holds the new definition"
    );
    // And the **other** seven are untouched.
    assert_eq!(
        std::fs::read_to_string(syntax.join("custom-1.msyn")).expect("readable"),
        a_definition(),
        "the import replaced a slot it was not asked to replace"
    );
}

#[test]
fn import_refuses_a_definition_that_parses_and_does_not_compile() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let ctx = a_ctx(dir.path());
    let source = dir.path().join("pattern.msyn");
    // The switch says the entries are **patterns**, and `[` is not one: the
    // file parses and the engine refuses it.
    std::fs::write(&source, "Name=Broken pattern\nUseRegex=1\nRed=[\n")
        .expect("the file is written");

    let code = cmd_syntax::import(&ctx, &source, None);
    assert_eq!(
        code, 2,
        "a definition that does not compile is refused: it would colour nothing"
    );
    assert!(
        !syntax_dir(dir.path()).join("custom-1.msyn").exists(),
        "the refused import wrote a file anyway"
    );
}

#[test]
fn the_built_in_definitions_have_the_labels_the_window_shows() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let rows = cmd_syntax::rows(&syntax_dir(dir.path()));
    let built_in: Vec<(&str, &str)> = rows
        .iter()
        .filter(|r| r.kind == "built-in")
        .map(|r| (r.name, r.label.as_str()))
        .collect();
    assert_eq!(
        built_in,
        vec![
            ("none", "None"),
            ("standard", "Standard keywords"),
            ("unix-shell", "Unix shell script"),
            ("cisco", "Cisco (network configuration)"),
            ("perl", "Perl syntax"),
            ("sql", "SQL syntax"),
        ],
        "one label for one definition — the same sentences the window's submenu shows"
    );
}
