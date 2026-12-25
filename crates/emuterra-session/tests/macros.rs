//! The **macro model** and the **macro files**.
//!
//! ## The claims this file exists for
//!
//! * **A macro round-trips through its file** — every step of the model is
//!   in the file and comes back out of it, byte for byte.
//! * **The control bytes survive as escapes.** A step's keys are **bytes**,
//!   and a file that lost one (by writing them as lossy UTF-8 text) would
//!   type the wrong thing. The mutation the task names is exactly that, and
//!   this test is what goes red.
//! * **A file that does not parse is set aside and never deleted** — the
//!   bytes may be the only copy of a macro nobody wrote down anywhere else.
//! * **A name that is not a file name is refused** — before anything is
//!   touched on the disk.
//! * **Every `macro.*` key is in exactly one section** — a key with no
//!   section is a key the settings page cannot show.

use std::path::PathBuf;

use emuterra_session::macros::{
    is_safe_name, macro_text, unescape_bytes, Macro, MacroError, MacroStore, Step, FILE_SUFFIX,
    SCHEMA,
};
use emuterra_session::sections::section_of;
use emuterra_session::{Paths, Settings};

/// A store of macros, in a temporary directory.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn store(&self) -> MacroStore {
        MacroStore::new(self.dir.path().join("macros"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir
            .path()
            .join("macros")
            .join(format!("{name}{FILE_SUFFIX}"))
    }
}

/// A macro with **one step of every kind** — the model's whole vocabulary.
fn every_kind() -> Macro {
    Macro::with_steps(
        "every-kind",
        vec![
            Step::Keys(b"ls -l\r".to_vec()),
            Step::Mouse(emuterra_session::macros::Gesture::new(
                emuterra_session::macros::GestureKind::DoubleClick,
                1,
                3,
                7,
            )),
            Step::Sleep(250),
            Step::WaitFor {
                text: "ready".to_string(),
                timeout_ms: Some(30_000),
            },
            Step::Call("login".to_string()),
            Step::Folder {
                name: "inside".to_string(),
                steps: vec![
                    Step::Keys(b"whoami\n".to_vec()),
                    Step::Sleep(10),
                    Step::Paused("a password prompt".to_string()),
                ],
            },
        ],
    )
}

#[test]
fn a_macro_round_trips_through_its_file() {
    let fx = Fixture::new();
    let store = fx.store();
    let m = every_kind();

    store.save(&m).expect("the macro is written");
    let back = store.load("every-kind").expect("the macro is read back");

    assert_eq!(back, m, "the macro came back different");
    assert_eq!(back.name, "every-kind");
    assert_eq!(back.steps.len(), 6);
}

#[test]
fn the_file_is_valid_toml_and_names_its_schema() {
    let fx = Fixture::new();
    let store = fx.store();
    store.save(&every_kind()).expect("the macro is written");

    let text = std::fs::read_to_string(fx.path("every-kind")).expect("the file is read");
    assert!(
        text.contains(&format!("schema = {SCHEMA}")),
        "the file does not name its schema: {text}"
    );
    // The file is parsed by the TOML crate on the way back in, so a file that
    // is not TOML cannot round-trip — this assertion is the direct one.
    let parsed: toml::Table = text.parse().expect("the file is a TOML table");
    assert_eq!(
        parsed.get("schema").and_then(|v| v.as_integer()),
        Some(SCHEMA as i64)
    );
}

#[test]
fn control_bytes_survive_as_escapes() {
    let fx = Fixture::new();
    let store = fx.store();
    // The bytes a terminal really sends: an escape sequence, a carriage
    // return, a NUL, a byte that is not UTF-8 and a quote.
    let bytes = vec![
        0x1b, b'[', b'3', b'1', b'm', b'\r', b'\n', 0x00, 0xff, b'\'', b'\\',
    ];
    let m = Macro::with_steps("escapes", vec![Step::Keys(bytes.clone())]);

    store.save(&m).expect("the macro is written");

    let text = std::fs::read_to_string(fx.path("escapes")).expect("the file is read");
    assert!(
        text.contains("\\x1b"),
        "the escape byte is not written as an escape: {text}"
    );
    assert!(
        text.contains("\\r"),
        "the carriage return is not written as an escape: {text}"
    );

    let back = store.load("escapes").expect("the macro is read back");
    match &back.steps[0] {
        Step::Keys(back_bytes) => assert_eq!(
            back_bytes, &bytes,
            "the bytes did not survive the file: {:?}",
            back_bytes
        ),
        other => panic!("the step changed shape: {other:?}"),
    }
}

#[test]
fn escaped_step_text_accepts_named_special_keys() {
    assert_eq!(
        unescape_bytes("a\\n\\t{Enter}{Tab}{Esc}{Backspace}{Up}{PgDn}").unwrap(),
        b"a\n\t\r\t\x1b\x7f\x1b[A\x1b[6~"
    );
    assert_eq!(unescape_bytes("{Unknown}").unwrap(), b"{Unknown}");
    assert_eq!(
        unescape_bytes("literal { brace").unwrap(),
        b"literal { brace"
    );
}

#[test]
fn a_file_that_does_not_parse_is_set_aside_and_never_deleted() {
    let fx = Fixture::new();
    let store = fx.store();
    let path = fx.path("broken");
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory is made");
    let broken = "this is not a TOML file at all\n";
    std::fs::write(&path, broken).expect("the broken file is written");

    let error = store
        .load("broken")
        .expect_err("the broken file is refused");

    // The bytes are **still there**, under a new name, and the error names it.
    match error {
        MacroError::Parse { path, detail } => {
            assert!(!detail.is_empty(), "the error says nothing about why");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                name.starts_with("broken.toml.bad-"),
                "the file was not set aside: {name}"
            );
            assert!(
                path.exists(),
                "the set-aside file is not there: {}",
                path.display()
            );
            assert_eq!(
                std::fs::read_to_string(&path).expect("the set-aside file is read"),
                broken,
                "the bytes are not the ones that were there"
            );
        }
        other => panic!("the wrong fault: {other:?}"),
    }
    assert!(
        !path.exists(),
        "the broken file is still under its own name"
    );
}

#[test]
fn a_name_that_is_not_a_file_name_is_refused() {
    let fx = Fixture::new();
    let store = fx.store();

    for name in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
        assert!(
            is_safe_name(name).is_err(),
            "the name {name:?} should not be a name of a file"
        );
        let error = store
            .save(&Macro::new(name))
            .expect_err("the name is refused");
        assert!(
            matches!(error, MacroError::BadName { .. }),
            "the wrong fault for {name:?}: {error:?}"
        );
        // Nothing was written, and nothing was touched: the directory does
        // not even exist.
        assert!(
            !fx.dir.path().join("macros").exists(),
            "the refused name created a directory"
        );
    }
}

#[test]
fn a_macro_that_is_not_there_is_not_found_and_nothing_is_written() {
    let fx = Fixture::new();
    let store = fx.store();
    let error = store.load("absent").expect_err("there is no such macro");
    assert!(matches!(error, MacroError::NotFound { .. }), "{error:?}");
    assert!(
        !fx.path("absent").exists(),
        "a macro that was not there was created"
    );
}

#[test]
fn a_step_of_a_kind_this_build_does_not_know_is_refused_and_kept() {
    let fx = Fixture::new();
    let store = fx.store();
    let path = fx.path("future");
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory is made");
    let text = "schema = 1\n\n[[steps]]\nkind = \"teleport\"\n";
    std::fs::write(&path, text).expect("the file is written");

    let error = store
        .load("future")
        .expect_err("the unknown step is refused");
    assert!(
        matches!(error, MacroError::UnknownStep { .. }),
        "the wrong fault: {error:?}"
    );
    // A file of a **newer** build is **not** thrown away: the bytes are
    // still under their own name.
    assert!(path.exists(), "the file of the newer build was set aside");
    assert_eq!(
        std::fs::read_to_string(&path).expect("the file is read"),
        text,
        "the bytes are not the ones that were there"
    );
}

#[test]
fn the_listing_holds_every_macro_and_the_removal_takes_one_away() {
    let fx = Fixture::new();
    let store = fx.store();
    assert_eq!(store.list().expect("the listing"), Vec::<String>::new());

    store
        .save(&Macro::new("beta"))
        .expect("the macro is written");
    store
        .save(&Macro::new("alpha"))
        .expect("the macro is written");

    assert_eq!(store.list().expect("the listing"), vec!["alpha", "beta"]);

    store.remove("alpha").expect("the macro is removed");
    assert_eq!(store.list().expect("the listing"), vec!["beta"]);
    assert!(
        matches!(
            store.remove("alpha").expect_err("the macro is gone"),
            MacroError::NotFound { .. }
        ),
        "removing it twice did not say it is not there"
    );
}

#[test]
fn the_macro_file_is_written_owner_only() {
    let fx = Fixture::new();
    let store = fx.store();
    store
        .save(&Macro::new("private"))
        .expect("the macro is written");
    let path = fx.path("private");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .expect("the file is there")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "the macro file is not owner-only (mode {:o})",
            mode & 0o777
        );
    }
    #[cfg(not(unix))]
    {
        assert!(path.exists(), "the macro file is not there");
    }
}

#[test]
fn a_macro_remembers_the_pane_it_was_recorded_in() {
    let fx = Fixture::new();
    let store = fx.store();
    let m = Macro::with_steps("pinned", vec![Step::Keys(b"ls\r".to_vec())]).in_pane(7);
    store.save(&m).expect("the macro is written");

    // The **file** names the pane: the macro is a macro of that pane, and
    // the pane is a fact that outlives the window.
    let text = std::fs::read_to_string(fx.path("pinned")).expect("the file is read");
    assert!(
        text.contains("pane = 7"),
        "the file does not name the pane: {text}"
    );
    assert_eq!(
        store.load("pinned").expect("the macro is read back"),
        m,
        "the macro came back different"
    );

    // A macro that names **no** pane is a macro that plays into the active
    // pane — and an old file says nothing about a pane.
    let plain = Macro::with_steps("plain", vec![Step::Keys(b"ls\r".to_vec())]);
    store.save(&plain).expect("the macro is written");
    let back = store.load("plain").expect("the macro is read back");
    assert_eq!(back.pane, None, "a macro that names no pane named one");
}

#[test]
fn the_default_directory_is_beside_the_settings_and_the_setting_moves_it() {
    crate::test_profile::ensure_private_profile();
    let paths = Paths::installed();
    let settings = Settings::default();
    assert_eq!(
        paths.macros_dir(&settings),
        paths.config.join("macros"),
        "the default is not <config>/macros"
    );

    let dir = tempfile::tempdir().expect("the temporary directory is made");
    let settings_file = dir.path().join("settings.toml");
    Settings::update(
        &settings_file,
        "macro.directory",
        "/tmp/macros-of-the-person",
    )
    .expect("the setting is written");
    let moved = Settings::load(&settings_file).expect("the settings are read back");
    assert_eq!(
        paths.macros_dir(&moved),
        PathBuf::from("/tmp/macros-of-the-person"),
        "the setting did not move the directory"
    );
}

#[test]
fn every_macro_key_is_in_a_section() {
    use emuterra_session::defaults::SPECS;

    let mut seen = 0;
    for spec in SPECS {
        if !spec.key.starts_with("macro.") {
            continue;
        }
        seen += 1;
        assert_eq!(
            section_of(spec.key),
            Some("Shell"),
            "the key {} is not in a section",
            spec.key
        );
    }
    assert!(seen > 0, "the schema has no macro key at all");
}

#[test]
fn the_text_of_a_macro_is_readable_and_holds_the_bytes_as_escapes() {
    let m = Macro::with_steps("readable", vec![Step::Keys(vec![0x1b, b'A'])]);
    let text = macro_text(&m);
    assert!(text.contains("[[steps]]"), "the text: {text}");
    assert!(text.contains("bytes = '\\x1bA'"), "the text: {text}");
}

#[test]
fn a_drag_a_wheel_and_modifiers_round_trip() {
    use emuterra_session::macros::{Gesture, GestureKind, MOD_CTRL, MOD_SHIFT};
    let fx = Fixture::new();
    let store = fx.store();
    let m = Macro::with_steps(
        "gestures",
        vec![
            Step::Mouse(Gesture::new(GestureKind::Drag, 1, 2, 3).ending_at(4, 9)),
            Step::Mouse(Gesture::new(GestureKind::Wheel, 0, 5, 6).with_notches(-3)),
            Step::Mouse(Gesture::new(GestureKind::Click, 3, 1, 1).with_mods(MOD_CTRL | MOD_SHIFT)),
        ],
    );
    store.save(&m).expect("written");
    assert_eq!(store.load("gestures").expect("read"), m);
}

#[test]
fn an_old_mouse_line_reads_as_it_always_did() {
    use emuterra_session::macros::{parse_macro, Gesture, GestureKind};
    let old = format!(
        "schema = {SCHEMA}\n\n[[steps]]\nkind = \"mouse\"\ngesture = \"wheel\"\nbutton = 0\nrow = 2\ncol = 3\n\n[[steps]]\nkind = \"mouse\"\ngesture = \"drag\"\nbutton = 1\nrow = 4\ncol = 5\n"
    );
    let m = parse_macro(&old, "old").expect("an old macro parses");
    assert_eq!(
        m.steps,
        vec![
            Step::Mouse(Gesture::new(GestureKind::Wheel, 0, 2, 3)),
            Step::Mouse(Gesture::new(GestureKind::Drag, 1, 4, 5)),
        ]
    );
    let Step::Mouse(w) = &m.steps[0] else {
        panic!()
    };
    assert_eq!((w.notches, w.mods), (1, 0), "one notch up, no modifiers");
}
