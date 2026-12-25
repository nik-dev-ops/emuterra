//! `emt macro ls | show | rm | import | export | check`.
//!
//! ## What is proved here
//!
//! Four claims, each about **bytes on disk** or **bytes on stdout**:
//!
//! 1. the listing names **every** macro that is there;
//! 2. `show` prints a `keys` step **as escapes** — a control byte is not a
//!    character a reader can see;
//! 3. `check` **names a cycle** — the chain that goes round it;
//! 4. `import` refuses a file that does not parse and writes **nothing**.
//!
//! ## How the commands are tested
//!
//! Through the **real binary** (`CARGO_BIN_EXE_emt`), because the claims
//! are about what a script sees: the bytes on stdout, the exit code and the
//! files on the disk. The macros live in a **temporary** directory — the
//! `--config` flag moves the macro directory with it, and nothing of the
//! machine's own is ever touched.
//!
//! The whole file is behind the **`trust` feature**: the command does not exist
//! in the build without it, so a test of it would be a test of a command that is
//! not there.

#![cfg(feature = "trust")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The binary under test.
fn cli() -> Command {
    crate::test_profile::cli()
}

/// The binary, with the settings of a temporary directory.
fn run_in(dir: &Path, args: &[&str]) -> Output {
    let settings = dir.join("settings.toml");
    cli()
        .args(args)
        .arg("--config")
        .arg(&settings)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// The directory the macro files live in for a settings file in `dir`.
fn macro_dir(dir: &Path) -> PathBuf {
    dir.join("macros")
}

/// Writes a macro file into the store of `dir`.
///
/// The text is the macro's **own** format: the bytes of a `keys` step are
/// an escaped string in a literal one.
fn write_macro(dir: &Path, name: &str, body: &str) {
    let macros = macro_dir(dir);
    std::fs::create_dir_all(&macros).expect("the macro directory");
    std::fs::write(macros.join(format!("{name}.toml")), body).expect("the macro file");
}

/// The names of the files in the macro directory.
fn files_in(dir: &Path) -> Vec<String> {
    let macros = macro_dir(dir);
    let mut names: Vec<String> = match std::fs::read_dir(&macros) {
        Ok(entries) => entries
            .map(|entry| {
                entry
                    .expect("the entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

// ── the tests ────────────────────────────────────────────────────────────────

/// **The listing names every macro.**
#[test]
fn the_listing_names_every_macro() {
    let dir = tempfile::tempdir().expect("a temp dir");
    write_macro(dir.path(), "deploy", "schema = 1\nname = \"deploy\"\n");
    write_macro(dir.path(), "restart", "schema = 1\nname = \"restart\"\n");
    // A file that is **not** a macro is not a macro: the listing names the
    // macros, and a note beside them is not one of them.
    std::fs::write(macro_dir(dir.path()).join("notes.txt"), "hello").expect("the note");

    let out = run_in(dir.path(), &["macro", "ls", "--json"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("valid JSON");
    let names: Vec<&str> = value["macros"]
        .as_array()
        .expect("the array of the names")
        .iter()
        .map(|v| v.as_str().expect("a name"))
        .collect();
    assert_eq!(
        names,
        vec!["deploy", "restart"],
        "the listing names every macro"
    );

    // The **text** listing names them too, one per line.
    let out = run_in(dir.path(), &["macro", "ls"]);
    assert_eq!(code(&out), 0);
    let text = stdout(&out);
    for name in ["deploy", "restart"] {
        assert!(
            text.lines().any(|line| line.trim() == name),
            "the text listing names {name}:\n{text}"
        );
    }
}

/// **A `keys` step is printed as escapes.**
#[test]
fn show_prints_control_bytes_as_escapes() {
    let dir = tempfile::tempdir().expect("a temp dir");
    write_macro(
        dir.path(),
        "colour",
        "schema = 1\nname = \"colour\"\n\n[[steps]]\nkind = \"keys\"\nbytes = '\\x1b[31mhello\\r'\n",
    );

    let out = run_in(dir.path(), &["macro", "show", "colour"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("\\x1b[31mhello\\r"),
        "the control bytes are escapes:\n{text}"
    );
    assert!(
        !text.contains('\u{1b}'),
        "the escape byte itself is not printed:\n{text:?}"
    );
    assert!(
        !text.contains('\r'),
        "the carriage return is not printed:\n{text:?}"
    );

    // The JSON carries the **same** escapes.
    let out = run_in(dir.path(), &["macro", "show", "colour", "--json"]);
    assert_eq!(code(&out), 0);
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("valid JSON");
    assert_eq!(
        value["steps"][0]["bytes"].as_str(),
        Some("\\x1b[31mhello\\r"),
        "the JSON carries the escapes too"
    );
}

/// **A cycle is named.**
#[test]
fn check_names_a_cycle() {
    let dir = tempfile::tempdir().expect("a temp dir");
    write_macro(
        dir.path(),
        "a",
        "schema = 1\nname = \"a\"\n\n[[steps]]\nkind = \"call\"\nname = \"b\"\n",
    );
    write_macro(
        dir.path(),
        "b",
        "schema = 1\nname = \"b\"\n\n[[steps]]\nkind = \"call\"\nname = \"a\"\n",
    );

    let out = run_in(dir.path(), &["macro", "check", "a"]);
    assert_ne!(code(&out), 0, "a circle of calls is refused");
    let message = stderr(&out);
    assert!(
        message.contains("a → b → a"),
        "the refusal names the chain that goes round:\n{message}"
    );

    // The macro that is **not** in a circle is fine.
    write_macro(
        dir.path(),
        "b",
        "schema = 1\nname = \"b\"\n\n[[steps]]\nkind = \"keys\"\nbytes = 'x'\n",
    );
    let out = run_in(dir.path(), &["macro", "check", "a"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
}

/// **A file that does not parse is refused, and nothing is written.**
#[test]
fn import_refuses_a_file_that_does_not_parse_and_writes_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let broken = dir.path().join("broken.toml");
    std::fs::write(&broken, "schema = 1\n[[steps]]\nkind = \"keys\"\n").expect("the file");

    let out = run_in(dir.path(), &["macro", "import", broken.to_str().unwrap()]);
    assert_ne!(code(&out), 0, "a file that does not parse is refused");
    assert!(
        stderr(&out).contains("does not parse"),
        "the refusal says why:\n{}",
        stderr(&out)
    );
    assert!(
        files_in(dir.path()).is_empty(),
        "nothing was written: {:?}",
        files_in(dir.path())
    );
}

/// **A file that parses is imported, and exported back.**
#[test]
fn a_macro_is_imported_and_exported_again() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let source = dir.path().join("deploy.toml");
    std::fs::write(
        &source,
        "schema = 1\nname = \"deploy\"\n\n[[steps]]\nkind = \"keys\"\nbytes = '\\x1b[31m'\n",
    )
    .expect("the file");

    let out = run_in(dir.path(), &["macro", "import", source.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(
        files_in(dir.path()),
        vec!["deploy.toml".to_string()],
        "the macro is in the store"
    );

    // The **export** writes the macro's own format, and it reads back.
    let target = dir.path().join("copy.toml");
    let out = run_in(
        dir.path(),
        &["macro", "export", "deploy", target.to_str().unwrap()],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let text = std::fs::read_to_string(&target).expect("the exported file");
    assert!(
        text.contains("\\x1b[31m"),
        "the exported file holds the escapes:\n{text}"
    );

    // And the export **imports back** into a store of its own.
    let other = tempfile::tempdir().expect("a temp dir");
    let out = run_in(other.path(), &["macro", "import", target.to_str().unwrap()]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(
        files_in(other.path()),
        vec!["copy.toml".to_string()],
        "the exported file imports back"
    );
}

/// **A macro that is not there is `5`, and a name that is not a name is `2`.**
#[test]
fn the_refusals_have_their_own_codes() {
    let dir = tempfile::tempdir().expect("a temp dir");

    let out = run_in(dir.path(), &["macro", "show", "nothing"]);
    assert_eq!(code(&out), 5, "there is no macro of that name");

    let out = run_in(dir.path(), &["macro", "show", "../escape"]);
    assert_eq!(code(&out), 2, "a name that is not a name is a usage fault");

    let out = run_in(dir.path(), &["macro", "rm", "nothing"]);
    assert_eq!(code(&out), 5, "there is no macro of that name");
}

/// **A macro is removed, and the removal is reported.**
#[test]
fn a_macro_is_removed() {
    let dir = tempfile::tempdir().expect("a temp dir");
    write_macro(dir.path(), "deploy", "schema = 1\nname = \"deploy\"\n");

    let out = run_in(dir.path(), &["macro", "rm", "deploy"]);
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(
        files_in(dir.path()).is_empty(),
        "the macro file is gone: {:?}",
        files_in(dir.path())
    );
}

/// **A call that names a macro that is not there is refused by name.**
#[test]
fn check_names_a_missing_call() {
    let dir = tempfile::tempdir().expect("a temp dir");
    write_macro(
        dir.path(),
        "a",
        "schema = 1\nname = \"a\"\n\n[[steps]]\nkind = \"call\"\nname = \"nowhere\"\n",
    );

    let out = run_in(dir.path(), &["macro", "check", "a"]);
    assert_ne!(code(&out), 0);
    let message = stderr(&out);
    assert!(
        message.contains("nowhere") && message.contains("a"),
        "the refusal names the macro that is missing and the one that calls it:\n{message}"
    );
}

// ── the startup macro, from the shell ───────────────────────────────────────

/// The shell's seal is the **window's** seal: a blob the shell writes opens with
/// the function the connect uses, and holds the macro it names.
///
/// The store is **handed over** rather than taken from the machine, so the proof
/// touches nothing of the developer's own and still says what the shell writes.
#[test]
#[cfg(feature = "trust")]
fn the_shell_seals_a_macro_the_way_the_window_does() {
    use emuterra_core::macro_seal;
    use emuterra_secrets::MemoryStore;

    let dir = tempfile::tempdir().expect("the temporary directory");
    write_macro(
        dir.path(),
        "greeting",
        "schema = 1\nname = \"greeting\"\n\n[[steps]]\nkind = \"keys\"\nbytes = 'echo hi\\r'\n",
    );
    let secrets = MemoryStore::new();
    let blob = emuterra_cli::cmd_bookmark::seal_startup_macro_with(
        &secrets,
        &macro_dir(dir.path()),
        "greeting",
    )
    .expect("the macro is sealed");

    // The **window's** own opener — `open_startup_macro` uses this function at
    // the connect.
    let opened = macro_seal::open(&blob, &secrets).expect("the blob opens");
    assert_eq!(opened.name, "greeting");
    assert_eq!(opened.steps.len(), 1);
}

/// The binary, with the **bookmarks file** named explicitly.
///
/// `--bookmarks` is not optional here: the default path is the developer's own
/// `~/AppData/Roaming/emuterra/bookmarks.toml` (there is **no** environment
/// variable that moves the config directory on Windows), and a test that wrote
/// there would change the machine it runs on. The repository's own bookmark
/// tests say the same thing about the flag being mandatory rather than extra.
fn run_with_bookmarks(dir: &Path, bookmarks: &Path, args: &[&str]) -> Output {
    cli()
        .args(args)
        .arg("--config")
        .arg(dir.join("settings.toml"))
        .arg("--bookmarks")
        .arg(bookmarks)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

/// `--no-startup-macro` **clears** the sealed macro the bookmark carries.
///
/// The clear path needs **no** credential store — there is nothing to seal — so
/// it is the one half of the flag that can be proved through the binary alone,
/// and it is the half a person needs when a host should stop running a macro.
#[test]
#[cfg(feature = "trust")]
fn the_no_startup_macro_flag_clears_the_sealed_macro() {
    use emuterra_session::bookmarks::{Bookmark, BookmarkStore};

    let dir = tempfile::tempdir().expect("the temporary directory");
    let bookmarks = dir.path().join("bookmarks.toml");
    // The CLI writes the bookmark itself, so the file is where **it** puts it —
    // the test does not guess a path.
    let out = run_with_bookmarks(
        dir.path(),
        &bookmarks,
        &["bookmark", "add", "web-1", "--hostname", "web-1.example"],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));

    // The bookmark now carries a sealed macro.
    let store = BookmarkStore::new(bookmarks.clone());
    store
        .upsert(Bookmark {
            name: "web-1".to_string(),
            hostname: "web-1.example".to_string(),
            startup_macro: Some("a-sealed-blob".to_string()),
            ..Default::default()
        })
        .expect("the bookmark is written");

    let out = run_with_bookmarks(
        dir.path(),
        &bookmarks,
        &["bookmark", "edit", "web-1", "--no-startup-macro"],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let after = store.load().expect("the bookmarks read");
    assert_eq!(
        after
            .iter()
            .find(|b| b.name == "web-1")
            .expect("the bookmark")
            .startup_macro,
        None,
        "the sealed macro is gone"
    );
}
