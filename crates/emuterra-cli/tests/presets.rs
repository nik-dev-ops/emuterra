//! `emt bookmark preset …` and `bookmark add --preset`.
//!
//! The claims are about **bytes and exit codes**: the file the command
//! writes, the text it prints and the code it leaves behind.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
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

/// The files a test owns: a config, a bookmarks file and a settings file, all
/// in **one** directory — the products' own paths are beside each other.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            "# PROD\nHost web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n\
             IdentityFile ~/.ssh/id_web\nHost db-1\n  HostName 192.0.2.11\n  User root\n",
        )
        .expect("the config is written");
        path
    }

    fn bookmarks(&self) -> PathBuf {
        self.path("bookmarks.toml")
    }

    fn presets(&self) -> PathBuf {
        self.path("presets.toml")
    }

    fn settings(&self) -> PathBuf {
        let path = self.path("settings.toml");
        std::fs::write(
            &path,
            "[ssh]\npassword_policy = \"ask\"\nsave_passwords = false\n",
        )
        .expect("the settings are written");
        path
    }

    /// The command line, with the three files named.
    fn argv(&self, args: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        v.push("--ssh-config".into());
        v.push(self.config().display().to_string());
        v.push("--bookmarks".into());
        v.push(self.bookmarks().display().to_string());
        v.push("--config".into());
        v.push(self.settings().display().to_string());
        v
    }

    fn run(&self, args: &[&str]) -> Output {
        let argv = self.argv(args);
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        run(&refs)
    }
}

/// The bytes of a file.
fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{} is read: {e}", path.display()))
}

/// The presets file as TOML.
fn the_presets(path: &Path) -> toml::Table {
    toml::from_str(&String::from_utf8(bytes(path)).expect("the file is UTF-8"))
        .expect("the file is TOML")
}

/// The bookmarks file as TOML.
fn the_bookmarks(path: &Path) -> toml::Table {
    toml::from_str(&String::from_utf8(bytes(path)).expect("the file is UTF-8"))
        .expect("the file is TOML")
}

// ---------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------

/// `preset save` writes the preset — beside the bookmarks file.
#[test]
fn saving_a_preset_writes_the_file_beside_the_bookmarks() {
    let f = Fixture::new();

    let o = f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let doc = the_presets(&f.presets());
    let table = doc["preset"].as_array().expect("the presets are an array");
    assert_eq!(table.len(), 1, "{doc:?}");
    assert_eq!(table[0]["name"].as_str(), Some("web"));
    assert_eq!(
        table[0]["identity_file"].as_str(),
        Some("~/.ssh/id_web"),
        "the key of the session is in the preset: {doc:?}"
    );
    assert!(
        doc["preset"].as_array().unwrap()[0]
            .get("hostname")
            .is_none(),
        "the **host** is not in the preset: {doc:?}"
    );
}

/// `preset ls` says what is there, and `--json` gives the same thing as data.
#[test]
fn listing_the_presets_says_what_is_there() {
    let f = Fixture::new();
    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);

    let o = f.run(&["bookmark", "preset", "ls"]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("web"), "{}", stdout(&o));

    let o = f.run(&["bookmark", "preset", "ls", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("the JSON parses");
    let arr = json.as_array().expect("an array");
    assert_eq!(arr.len(), 1, "{json}");
    assert_eq!(arr[0]["name"], "web");
    assert_eq!(arr[0]["default"], false);
}

/// `preset apply` makes the preset **the one new sessions get** — and says
/// so, so that a person knows the existing bookmarks are untouched.
#[test]
fn applying_a_preset_makes_it_the_default_for_new_sessions() {
    let f = Fixture::new();
    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);

    let o = f.run(&["bookmark", "preset", "apply", "web"]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(
        stdout(&o).contains("not changed"),
        "the command says that the existing bookmarks are not changed: {}",
        stdout(&o)
    );
    let doc = the_presets(&f.presets());
    assert_eq!(doc["default"].as_str(), Some("web"), "{doc:?}");
}

/// A preset that is not there is **"not found"** (5) and not a usage fault:
/// it is the same answer `bookmark rm` gives for a bookmark that is not there.
#[test]
fn a_preset_that_is_not_there_is_not_found() {
    let f = Fixture::new();

    let o = f.run(&["bookmark", "preset", "apply", "nope"]);

    assert_eq!(code(&o), 5, "{}", stderr(&o));
    assert!(stderr(&o).contains("nope"), "{}", stderr(&o));
}

/// `preset rm` removes it, and removing one that is not there is 5 as well.
#[test]
fn removing_a_preset_removes_it() {
    let f = Fixture::new();
    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);

    let o = f.run(&["bookmark", "preset", "rm", "web"]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let doc = the_presets(&f.presets());
    assert!(doc.get("preset").is_none(), "the preset is gone: {doc:?}");

    let o = f.run(&["bookmark", "preset", "rm", "web"]);
    assert_eq!(code(&o), 5, "{}", stderr(&o));
}

/// A host that is not there cannot be captured.
#[test]
fn capturing_a_host_that_does_not_exist_is_a_usage_fault() {
    let f = Fixture::new();

    let o = f.run(&["bookmark", "preset", "save", "web", "--from", "nope"]);

    assert_eq!(code(&o), 2, "{}", stderr(&o));
    assert!(
        !f.presets().exists(),
        "nothing is written when the capture failed"
    );
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// **A preset changes new bookmarks only** — proved on the bytes of the
/// bookmarks file, from the shell.
#[test]
fn saving_a_preset_does_not_change_the_bookmarks() {
    let f = Fixture::new();
    f.run(&[
        "bookmark",
        "add",
        "old",
        "--hostname",
        "192.0.2.30",
        "--user",
        "ops",
    ]);
    let before = bytes(&f.bookmarks());

    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);
    f.run(&["bookmark", "preset", "apply", "web"]);
    f.run(&["bookmark", "preset", "rm", "web"]);

    assert_eq!(
        before,
        bytes(&f.bookmarks()),
        "the bookmarks file is byte for byte the same: the presets are in \
         their own file"
    );
}

/// `bookmark add --preset` applies the preset to the **new** bookmark.
#[test]
fn a_new_bookmark_starts_from_the_preset() {
    let f = Fixture::new();
    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);

    let o = f.run(&[
        "bookmark",
        "add",
        "new",
        "--hostname",
        "192.0.2.40",
        "--user",
        "ops",
        "--preset",
        "web",
    ]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let doc = the_bookmarks(&f.bookmarks());
    let b = &doc["bookmark"][0];
    assert_eq!(b["name"].as_str(), Some("new"));
    assert_eq!(
        b["identity_file"].as_str(),
        Some("~/.ssh/id_web"),
        "the key of the preset is the key of the new bookmark: {doc:?}"
    );
    assert_eq!(b["auth"]["mode"].as_str(), Some("ask"), "{doc:?}");
    assert_eq!(b["auth"]["remember"].as_bool(), Some(false), "{doc:?}");
    assert_eq!(b["syntax"].as_str(), Some("standard"), "{doc:?}");
}

/// The **default** preset is what a new bookmark starts from, when no preset
/// is named.
#[test]
fn the_default_preset_is_what_a_new_bookmark_starts_from() {
    let f = Fixture::new();
    f.run(&["bookmark", "preset", "save", "web", "--from", "web-1"]);
    f.run(&["bookmark", "preset", "apply", "web"]);

    let o = f.run(&["bookmark", "add", "new", "--hostname", "192.0.2.41"]);

    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let doc = the_bookmarks(&f.bookmarks());
    assert_eq!(
        doc["bookmark"][0]["identity_file"].as_str(),
        Some("~/.ssh/id_web"),
        "the default preset is applied: {doc:?}"
    );
}

/// A preset that is not there is refused and **nothing is written**.
#[test]
fn a_preset_that_is_not_there_writes_no_bookmark() {
    let f = Fixture::new();

    let o = f.run(&[
        "bookmark",
        "add",
        "new",
        "--hostname",
        "192.0.2.42",
        "--preset",
        "nope",
    ]);

    assert_eq!(code(&o), 5, "{}", stderr(&o));
    assert!(
        !f.bookmarks().exists(),
        "nothing is written: a bookmark created without the settings the \
         person asked for is a bookmark that is wrong in a way nobody notices"
    );
}
