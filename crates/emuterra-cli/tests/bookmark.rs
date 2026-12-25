//! `emt bookmark` — the integration tests.
//!
//! This is a **second** set next to `cli.rs` because `bookmark` is the first CLI
//! subset that **writes** a file: `cli.rs` proves that `~/.ssh/config` does not
//! change, and here we prove what happens in `bookmarks.toml` — what is saved,
//! what is deleted and which faults have which exit code.
//!
//! **No test touches the user's file.** Each one creates its own temporary
//! directory and passes it in through `--bookmarks`, because the default path
//! leads to `~/.config/emuterra/bookmarks.toml` — and a test that wrote there
//! would destroy or overwrite the real bookmarks on a developer machine. That is
//! why `--bookmarks` is a mandatory flag in this file and not an extra.

use std::path::PathBuf;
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

/// The paths that every test has to pass in: `bookmarks.toml` and `settings.toml`
/// in the same temporary directory.
///
/// `settings.toml` is passed in **explicitly** because `BookmarkStore::new` reads
/// the developer default settings (`~/.config/emuterra/settings.toml`), and the
/// number of rotated backups and the lock policy would depend on what the user
/// has on the machine — the test would fail or pass depending on someone else's
/// file.
struct Store {
    _d: tempfile::TempDir,
    bookmarks: PathBuf,
    settings: PathBuf,
}

impl Store {
    fn new() -> Store {
        let d = tempfile::tempdir().unwrap();
        Store {
            bookmarks: d.path().join("bookmarks.toml"),
            settings: d.path().join("settings.toml"),
            _d: d,
        }
    }

    /// The arguments that every command gets: the files are explicit.
    fn args(&self, rest: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = rest.iter().map(|s| (*s).to_string()).collect();
        v.push("--bookmarks".into());
        v.push(self.bookmarks.display().to_string());
        v.push("--config".into());
        v.push(self.settings.display().to_string());
        v
    }

    fn run(&self, rest: &[&str]) -> Output {
        let v = self.args(rest);
        let r: Vec<&str> = v.iter().map(String::as_str).collect();
        run(&r)
    }

    fn exists(&self) -> bool {
        self.bookmarks.exists()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.bookmarks).unwrap_or_default()
    }

    fn doc(&self) -> toml::Table {
        toml::from_str(&self.text()).unwrap_or_else(|e| {
            panic!(
                "bookmarks.toml is not TOML ({e}); content:\n{}",
                self.text()
            )
        })
    }
}

/// `bookmarks.toml` as the design describes it — with the two fields `Bookmark`
/// does **not** know (`pinned`, `updated_at`), a `[meta]` table, a key inside a
/// tunnel (`keepalive`) and the version mark `schema = 3`.
///
/// `color` and `order` are **fields of the type** since the accent
/// colour and the stable order arrived, so the file writes them and the type
/// reads them — they are not passthrough keys any more.
///
/// The fixture is **written by hand**, not generated from `Bookmark::default()`:
/// the source of the claim is the plan, and a fixture that generated itself could
/// not catch the loss of fields the type does not know.
const FILE_FROM_PLAN: &str = r##"
schema = 3

[meta]
source = "manual"

[[bookmark]]
name = "legacy box (old ciphers)"
group = "legacy"
alias = "legacy-1"
hostname = "192.0.2.82"
port = 22
user = "root"
auth = { mode = "password", remember = true }
legacy_algorithms = true
note = "Acme ticket #4821 — old ciphers."
tags = ["legacy", "acme"]
color = "#d08770"
pinned = true
order = 10
updated_at = "2026-10-15T20:11:00Z"

[[bookmark.tunnels]]
name = "postgres"
kind = "local"
bind = "127.0.0.1"
local_port = 15432
remote_host = "localhost"
remote_port = 5432
autostart = true
label = "postgres"
keepalive = true
"##;

// ── basic flow: add → ls → rm ──────────────────────────────────────────────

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

/// Whether a JSON document carries `path` as a **value**, anywhere in it.
///
/// Comparing JSON **text** against a path breaks as soon as the path contains a
/// character JSON escapes, and on Windows a path is full of them: `\` serialises
/// as `\\`. Three tests failed on a real Windows machine for that reason alone,
/// against output that was correct.
///
/// Parsing and comparing values is also a **stronger** claim than a substring
/// match — a JSON string containing a newline satisfies a naive `contains` against
/// a path that happens to contain one, and cannot satisfy a parsed value.
fn json_carries(j: &str, path: &std::path::Path) -> bool {
    fn walk(v: &serde_json::Value, path: &std::path::Path) -> bool {
        match v {
            serde_json::Value::String(s) => std::path::Path::new(s) == path,
            serde_json::Value::Array(a) => a.iter().any(|x| walk(x, path)),
            serde_json::Value::Object(o) => o.values().any(|x| walk(x, path)),
            _ => false,
        }
    }
    serde_json::from_str::<serde_json::Value>(j)
        .map(|v| walk(&v, path))
        .unwrap_or(false)
}

/// The smallest flow that has to work: `add` creates, `ls` sees, `rm` deletes.
///
/// Without it the other commands have nothing to run on, and a test that only
/// looks at `ls` on a hand-written file would not show that `add` writes into the
/// file that `ls` really reads.
#[test]
fn add_ls_rm_cover_one_bookmark() {
    let s = Store::new();

    let o = s.run(&["bookmark", "add", "web", "--hostname", "10.0.0.1"]);
    assert_eq!(code(&o), 0, "add has to succeed: {}", stderr(&o));
    assert!(s.exists(), "`add` has to create the file: {}", s.text());

    let o = s.run(&["bookmark", "ls"]);
    assert_eq!(code(&o), 0, "ls: {}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.contains("web"),
        "ls has to see exactly the bookmark that was written: {out}"
    );
    assert!(out.contains("10.0.0.1"), "ls shows the hostname: {out}");

    let o = s.run(&["bookmark", "rm", "web"]);
    assert_eq!(code(&o), 0, "rm: {}", stderr(&o));

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(
        v.as_array().map(Vec::len),
        Some(0),
        "after `rm` the list is empty: {}",
        stdout(&o)
    );
}

#[test]
fn tag_add_ls_rm_cover_one_bookmark() {
    let s = Store::new();
    let added = s.run(&["bookmark", "add", "web", "--hostname", "192.0.2.10"]);
    assert_eq!(code(&added), 0, "add: {}", stderr(&added));

    let tagged = s.run(&["bookmark", "tag", "add", "web", "Prod"]);
    assert_eq!(code(&tagged), 0, "tag add: {}", stderr(&tagged));
    assert_eq!(s.doc()["bookmark"][0]["tags"][0].as_str(), Some("prod"));

    let listed = s.run(&["bookmark", "tag", "ls", "web"]);
    assert_eq!(code(&listed), 0, "tag ls: {}", stderr(&listed));
    assert!(stdout(&listed).contains("prod"), "{}", stdout(&listed));

    let removed = s.run(&["bookmark", "tag", "rm", "web", "prod"]);
    assert_eq!(code(&removed), 0, "tag rm: {}", stderr(&removed));
    assert!(s.doc()["bookmark"][0]["tags"]
        .as_array()
        .unwrap()
        .is_empty());
}

/// An empty result is **explicit** and carries an action.
///
/// An empty list is not a fault — a fresh `bookmarks.toml` on a new installation
/// is legitimately empty. The message still has to say how the first bookmark is
/// reached, otherwise the user sees nothing and has nowhere to start.
#[test]
fn an_empty_list_is_explicit_and_carries_an_action() {
    let s = Store::new();

    let o = s.run(&["bookmark", "ls"]);

    assert_eq!(code(&o), 0, "an empty list is not a fault: {}", stderr(&o));
    let out = format!("{}{}", stdout(&o), stderr(&o));
    assert!(
        out.contains("emt bookmark add"),
        "the message has to show the action that fills the list: {out}"
    );
}

/// `ls` is **sorted by name**. Without sorting the order depends on the order of
/// writing, so two machines with the same set of bookmarks give a different
/// `ls --json` and a script that diffs it reports a false change.
#[test]
fn ls_is_sorted_by_name() {
    let s = Store::new();
    for name in ["zulu", "alfa", "mike"] {
        let o = s.run(&["bookmark", "add", name, "--hostname", "10.0.0.1"]);
        assert_eq!(code(&o), 0, "add {name}: {}", stderr(&o));
    }

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let names: Vec<&str> = v
        .as_array()
        .expect("an array")
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();

    assert_eq!(
        names,
        vec!["alfa", "mike", "zulu"],
        "the order has to be by name"
    );
}

/// `--group` narrows the list. The group is optional in `Bookmark`, so the filter
/// has to tell "no group" from "an empty group" — both are `None` in TOML.
#[test]
fn ls_filters_by_group() {
    let s = Store::new();
    s.run(&[
        "bookmark",
        "add",
        "a",
        "--hostname",
        "10.0.0.1",
        "--group",
        "acme",
    ]);
    s.run(&[
        "bookmark",
        "add",
        "b",
        "--hostname",
        "10.0.0.2",
        "--group",
        "home",
    ]);
    s.run(&["bookmark", "add", "c", "--hostname", "10.0.0.3"]);

    let o = s.run(&["bookmark", "ls", "--group", "acme", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let names: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();

    assert_eq!(names, vec!["a"], "only the members of the asked-for group");
}

/// **`bookmark add` must not wipe a `bookmarks.toml` it does not know.**
///
/// This is the claim an earlier bug broke: a `BookmarkFile` without a
/// `passthrough` field turned reading the file into a shape that contains no
/// `color`, `pinned`, `order`, `updated_at`, `[meta]` nor `schema = 3` — so the
/// **first** `add` quietly rewrote the user's file without them and without a
/// message. The result was a file smaller than the one the user wrote and with no
/// backup before the loss (the first `save` rotates nothing because
/// `bookmarks.toml` exists at that point but the `.1` slot is not filled yet).
///
/// The claim also carries **that the write happened** (`all.len() == 2`), because
/// otherwise the test would fail because `add` did not run at all, not because
/// data was lost.
#[test]
fn add_does_not_swallow_keys_it_does_not_know_or_the_version_mark() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, FILE_FROM_PLAN).unwrap();

    let o = s.run(&["bookmark", "add", "new", "--hostname", "10.9.9.9"]);

    assert_eq!(code(&o), 0, "add has to pass: {}", stderr(&o));
    let doc = s.doc();
    assert_eq!(
        doc["bookmark"].as_array().map(Vec::len),
        Some(2),
        "the write happened (the exit form of the claim): {doc:?}"
    );
    assert_eq!(
        doc["schema"].as_integer(),
        Some(3),
        "`schema = N` is not lowered to the version of this build: {doc:?}"
    );
    assert_eq!(
        doc["meta"]["source"].as_str(),
        Some("manual"),
        "the table that `BookmarkFile` does not describe is preserved: {doc:?}"
    );
    let old = doc["bookmark"]
        .as_array()
        .and_then(|a| a.first())
        .expect("the first bookmark is still there");
    for (key, expected) in [
        ("color", toml::Value::String("#d08770".into())),
        ("pinned", toml::Value::Boolean(true)),
        ("order", toml::Value::Integer(10)),
        (
            "updated_at",
            toml::Value::String("2026-10-15T20:11:00Z".into()),
        ),
    ] {
        assert_eq!(
            old[key], expected,
            "`{key}` from the older format survives `bookmark add`: {doc:?}"
        );
    }
    assert_eq!(
        old["tunnels"][0]["keepalive"].as_bool(),
        Some(true),
        "a key that `TunnelSpec` does not know is preserved in the tunnel: {doc:?}"
    );
}

/// A second pass through the same read-modify-write. The first `add` has just
/// rewritten the file into **our** shape, so the loss of fields would appear
/// only in the second — and a test that looks at only the first write would not
/// see it.
#[test]
fn a_second_write_does_not_lose_what_the_first_saved() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, FILE_FROM_PLAN).unwrap();

    let first = s.run(&["bookmark", "add", "first", "--hostname", "10.0.0.1"]);
    assert_eq!(code(&first), 0, "{}", stderr(&first));
    let after_first = s.doc();

    let second = s.run(&["bookmark", "add", "second", "--hostname", "10.0.0.2"]);
    assert_eq!(code(&second), 0, "{}", stderr(&second));

    let doc = s.doc();
    assert_eq!(
        doc["schema"], after_first["schema"],
        "the version mark: {doc:?}"
    );
    assert_eq!(
        doc["meta"], after_first["meta"],
        "the top-level keys: {doc:?}"
    );
    assert_eq!(
        doc["bookmark"][0], after_first["bookmark"][0],
        "the fields `Bookmark` does not know: {doc:?}"
    );
}

/// `rm` is the same read-modify-write: **the deletion** also has to preserve the
/// keys we do not know.
///
/// Omitting it would be justified only if `rm` wrote the file from scratch
/// instead of from the read shape — and that is exactly not the real mechanism
/// (`BookmarkStore::remove` goes through `locked_edit`, so it reads, changes and
/// writes the whole thing).
#[test]
fn rm_does_not_swallow_keys_it_does_not_know() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, FILE_FROM_PLAN).unwrap();

    let o = s.run(&["bookmark", "rm", "legacy box (old ciphers)"]);
    assert_eq!(code(&o), 0, "rm has to pass: {}", stderr(&o));

    let doc = s.doc();
    assert_eq!(
        doc["bookmark"].as_array().map(Vec::len),
        Some(0),
        "the only bookmark was deleted: {doc:?}"
    );
    assert_eq!(
        doc["schema"].as_integer(),
        Some(3),
        "the version mark: {doc:?}"
    );
    assert_eq!(
        doc["meta"]["source"].as_str(),
        Some("manual"),
        "keys that `BookmarkFile` does not describe survive `rm` too: {doc:?}"
    );
}

/// Unknown keys are **visible** through `ls`, under one stable field.
///
/// `Bookmark::passthrough` is already on disk and already preserved; the only
/// decision is whether `ls` shows it. That is why there is one field, `extra`,
/// whose shape is always a table.
#[test]
fn ls_json_carries_unknown_keys_under_extra() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, FILE_FROM_PLAN).unwrap();

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let b = v.as_array().unwrap().first().expect("one bookmark");

    assert_eq!(
        b["extra"]["pinned"].as_bool(),
        Some(true),
        "the value of an unknown key is carried verbatim: {b}"
    );
    assert_eq!(
        b["extra"]["updated_at"].as_str(),
        Some("2026-10-15T20:11:00Z"),
        "and the unknown key's own value: {b}"
    );
    assert!(
        b["extra"].get("color").is_none(),
        "a field the type knows is not an unknown key: {b}"
    );
    assert!(
        b["extra"].get("order").is_none(),
        "and the stable order with it: {b}"
    );
    assert_eq!(
        b["tunnels"][0]["extra"]["keepalive"].as_bool(),
        Some(true),
        "and in the tunnel too: {b}"
    );
}

/// The bookmark's **colour** and **order** are fields of the type, and the
/// JSON says so.
///
/// `color` and `order` are typed fields of `Bookmark` (the accent
/// colour and the stable order), so a script that reads `ls --json` must be
/// able to read them **by name** and not dig them out of `extra` — and they
/// are **left out** when the bookmark has none, because a field that is
/// `null` says "there is no value" in a way a script cannot tell from "the
/// program did not know about this".
#[test]
fn ls_json_carries_color_and_order_and_leaves_them_out_when_there_are_none() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, FILE_FROM_PLAN).unwrap();

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let b = v.as_array().unwrap().first().expect("one bookmark");

    assert_eq!(
        b["color"].as_str(),
        Some("#d08770"),
        "the accent colour, by name: {b}"
    );
    assert_eq!(
        b["order"].as_i64(),
        Some(10),
        "and the stable order, by name: {b}"
    );

    // A bookmark with neither: the keys are **not there** — not `null`.
    let s = Store::new();
    s.run(&["bookmark", "add", "plain", "--hostname", "10.0.0.1"]);

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let b = v.as_array().unwrap().first().expect("one bookmark");

    assert!(
        b.get("color").is_none(),
        "a bookmark without a colour has no `color` key: {b}"
    );
    assert!(
        b.get("order").is_none(),
        "and a bookmark without an order has no `order` key: {b}"
    );
}

/// `extra` exists **always**, empty when there are no unknown keys.
///
/// A field that appears only occasionally gives a script no stable contract: a
/// script that reads `b["extra"]["color"]` gets `null` instead of "there is no
/// such value", and the difference between "the field does not exist" and "the
/// field is empty" is exactly what this contract must not leave undetermined.
#[test]
fn extra_always_exists_even_when_empty() {
    let s = Store::new();
    s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let b = v.as_array().unwrap().first().unwrap();

    assert_eq!(
        b["extra"],
        serde_json::json!({}),
        "the field always exists and is empty when there are no unknown keys: {b}"
    );
}

// ── the JSON contract ──────────────────────────────────────────────────────

/// The fields of `ls --json` are a **contract**: the names and the meaning do not
/// change.
///
/// This is the first test that fails on the old code because there was no
/// `bookmark` command at all (`emt bookmark` failed as an unknown command).
#[test]
fn ls_json_has_stable_fields_and_values() {
    let s = Store::new();
    let o = s.run(&[
        "bookmark",
        "add",
        "legacy-1",
        "--hostname",
        "192.0.2.82",
        "--port",
        "2222",
        "--user",
        "root",
        "--group",
        "acme",
        "--alias",
        "legacy-1-alias",
        "--note",
        "ticket #4821",
        "--tag",
        "legacy",
        "--tag",
        "acme",
    ]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));

    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let b = v
        .as_array()
        .expect("an array")
        .first()
        .expect("one bookmark")
        .clone();

    assert_eq!(b["name"], "legacy-1");
    assert_eq!(b["hostname"], "192.0.2.82");
    assert_eq!(b["port"], 2222);
    assert_eq!(b["user"], "root");
    assert_eq!(b["group"], "acme");
    assert_eq!(b["alias"], "legacy-1-alias");
    assert_eq!(b["note"], "ticket #4821");
    assert_eq!(b["tags"], serde_json::json!(["legacy", "acme"]));
    assert_eq!(b["legacy_algorithms"], false);
    assert!(b["tunnels"].is_array(), "`tunnels` is always an array: {b}");
    for field in ["auth", "extra"] {
        assert!(
            b.get(field).is_some(),
            "the field `{field}` has to exist in every record: {b}"
        );
    }
    // A bookmark the command line added has neither a colour nor an order:
    // the two keys are **not there** — a script must not have to tell "no
    // value" from "a field the program does not know".
    for field in ["color", "order"] {
        assert!(
            b.get(field).is_none(),
            "the field `{field}` is left out when the bookmark has none: {b}"
        );
    }
}

/// `add --json` carries the **same record** as an element of `ls --json`, plus the
/// full path of the file it was written to.
///
/// A script that adds a bookmark and immediately reads the list must not have to
/// deal with two shapes of the same concept — that is why the record under
/// `bookmark` is identical to the list element. `path` is the **full** path and
/// does not use `~`: JSON is a contract for scripts, and `~` is shell syntax.
#[test]
fn add_json_has_the_same_shape_as_ls_plus_the_path() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "web", "--hostname", "10.0.0.1", "--json"]);
    assert_eq!(code(&o), 0, "add --json: {}", stderr(&o));
    let added: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");

    let o = s.run(&["bookmark", "ls", "--json"]);
    let list: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let from_list = list.as_array().unwrap().first().unwrap().clone();

    assert_eq!(
        added["bookmark"], from_list,
        "`add --json` and `ls --json` have to speak the same shape about a bookmark"
    );
    assert_eq!(
        added["path"],
        s.bookmarks.display().to_string(),
        "JSON carries the full path a script can open: {added}"
    );
    // "Not shortened" is "does not **begin** with `~/`", not "contains no `~`".
    //
    // An earlier version of this assertion was `!path.contains('~')`, and it
    // failed on Windows with a message that had nothing wrong with it:
    //
    //   JSON must not shorten the path to `~`: {…"path":
    //   "C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\.tmpnlmDxk\\bookmarks.toml"}
    //
    // `RUNNER~1` is Windows' **8.3 short name** for the account directory — the
    // runner's `%TEMP%` is short-spelled, and every path built under it carries a
    // tilde that no code here produced. The claim is about the `~/` *prefix*
    // `display_path` produces, so that is what is asserted.
    let path = added["path"].as_str().unwrap();
    assert!(
        !(path == "~" || path.starts_with("~/")),
        "JSON must not shorten the path to `~`: {added}"
    );
}

/// `rm --json` carries **what was deleted and how much is left**.
#[test]
fn rm_json_has_removed_and_total() {
    let s = Store::new();
    s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);
    s.run(&["bookmark", "add", "b", "--hostname", "10.0.0.2"]);

    let o = s.run(&["bookmark", "rm", "a", "--json"]);
    assert_eq!(code(&o), 0, "rm --json: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");

    assert_eq!(v["removed"], "a", "the name of the deleted one: {v}");
    assert_eq!(v["total"], 1, "how much is left: {v}");
    assert_eq!(
        v["path"],
        s.bookmarks.display().to_string(),
        "JSON carries the full path: {v}"
    );
}

// ── exit codes (a stable contract for scripts) ─────────────────────────────

/// `add` does **not overwrite** an existing bookmark: there is no write path by
/// which a mistyped name turns into a loss of configuration.
///
/// `upsert` by name exists and `bookmark add` calls it — but `add` first asks
/// `load()` whether the name already exists and refuses. Why: Overwriting would,
/// on a wrong name, quietly take down the tunnels, tags and note of an existing
/// bookmark, and `bookmarks.toml.1` does not exist at that moment yet (the first
/// `save` rotates nothing).
#[test]
fn add_does_not_overwrite_an_existing_bookmark() {
    let s = Store::new();
    s.run(&[
        "bookmark",
        "add",
        "web",
        "--hostname",
        "10.0.0.1",
        "--user",
        "root",
    ]);
    let before = s.text();

    let o = s.run(&["bookmark", "add", "web", "--hostname", "10.9.9.9"]);

    assert_eq!(
        code(&o),
        8,
        "an existing bookmark = 8; that is not a usage fault (2) nor exit 5 (not found)"
    );
    assert_eq!(s.text(), before, "the file has to stay untouched");
    let msg = format!("{}{}", stdout(&o), stderr(&o));
    assert!(msg.contains("web"), "the message names the bookmark: {msg}");
    assert!(
        msg.contains("emt bookmark rm"),
        "the message says what the user can do: {msg}"
    );
}

/// `rm` of a name that does not exist is **5** ("found nothing") and offers the
/// neighbouring names — the same thing `show` does for hosts.
#[test]
fn rm_of_a_nonexistent_one_is_5_and_offers_neighbours() {
    let s = Store::new();
    s.run(&["bookmark", "add", "webserver", "--hostname", "10.0.0.1"]);

    let o = s.run(&["bookmark", "rm", "websrver"]);

    assert_eq!(code(&o), 5, "no such bookmark = 5");
    let msg = stderr(&o);
    assert!(
        msg.contains("websrver"),
        "the message names the asked-for name: {msg}"
    );
    assert!(
        msg.contains("webserver"),
        "the message offers the existing name that is one character away: {msg}"
    );
    assert!(
        msg.contains("emt bookmark ls"),
        "the message says how to see what exists: {msg}"
    );
}

/// A damaged `bookmarks.toml` is **8** and the message names the file that has to
/// be fixed.
///
/// `Unreadable` and `Parse` are two different faults with different cures (the
/// first: permissions/deleting the file, the second: fixing the TOML), but both
/// are "this cannot be read", so both go into the same exit code. The message
/// does **not** overwrite the file with default values.
#[test]
fn a_damaged_bookmarks_toml_is_8_and_names_the_file() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, "bookmark = [\n").unwrap();
    let before = s.text();

    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);

    assert_eq!(code(&o), 8, "damaged TOML = 8");
    assert_eq!(s.text(), before, "the damaged file must not be rewritten");
    let msg = stderr(&o);
    assert!(
        names(&msg, &s.bookmarks),
        "the message names the file that has to be fixed: {msg}"
    );
}

/// A path that exists but is **not a file** (a directory on the path) is
/// `Unreadable`, not `Parse` — and it is not overwritten at all.
///
/// `rename` asks for write permission on the **directory**, not on the file, so a
/// quiet "the file does not exist" answer would put `bookmarks.toml` in the place
/// of the user's directory. The same shape as
/// `config_set_does_not_overwrite_a_file_that_is_not_readable`.
#[test]
fn an_unreadable_bookmarks_file_is_8_and_is_not_replaced() {
    let s = Store::new();
    std::fs::create_dir_all(&s.bookmarks).unwrap();

    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);

    assert_eq!(code(&o), 8, "an unreadable file = 8: {}", stderr(&o));
    assert!(
        s.bookmarks.is_dir(),
        "the directory on the path of the file is NOT replaced — the user would \
         lose every bookmark without a message"
    );
    let msg = stderr(&o);
    assert!(
        names(&msg, &s.bookmarks),
        "the message names the file: {msg}"
    );
}

/// A taken lock is **8** and the message offers an action, not the name of the
/// lock file.
///
/// The user does not know that `bookmarks.toml.lock` exists, so that name tells
/// him nothing; the action that is offered is `general.lock_wait_ms`.
#[test]
fn a_taken_lock_is_8_and_offers_an_action() {
    let s = Store::new();
    std::fs::write(
        &s.settings,
        "[general]\nlock_wait_ms = 100\nlock_stale_ms = 86400000\n",
    )
    .unwrap();
    // The lock is created with "foreign" ownership: the file exists and has a
    // fresh `mtime`, so `general.lock_stale_ms` will not take it over, even if
    // the test process is delayed under parallel load. Stopping a real `emuterra`
    // command would not be deterministic.
    let lock = s.bookmarks.with_extension("toml.lock");
    std::fs::write(&lock, "").unwrap();

    let o = s.run(&["bookmark", "add", "b", "--hostname", "10.0.0.2"]);

    let msg = stderr(&o);
    assert_eq!(code(&o), 8, "a taken lock = 8: {msg}");
    assert!(lock.exists(), "a fresh foreign lock remains in place");
    assert!(
        msg.contains("cannot lock") && names(&msg, &s.bookmarks),
        "the message names the file that is being written: {msg}"
    );
    assert!(
        msg.contains("general.lock_wait_ms"),
        "the message offers an action: {msg}"
    );
    let without_path = msg.replace(s.bookmarks.to_str().unwrap(), "<FILE>");
    assert!(
        !without_path.contains(".lock") || without_path.contains("general.lock_wait_ms"),
        "the message must not name the lock file — the user does not know it: {msg}"
    );
}

/// A successful write **leaves** neither a lock nor a temporary file in the config
/// directory.
#[test]
fn a_successful_write_leaves_no_lock_and_no_temporary_file() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));

    let dir = s.bookmarks.parent().unwrap();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();

    assert_eq!(
        names,
        vec!["bookmarks.toml".to_string()],
        "after a successful `add` there is neither a lock nor a temporary file in \
         the config directory: {names:?}"
    );
    // `settings.toml` exists only because some test in the row wrote it; nobody
    // writes it here, so the list has to be exactly this.
}

/// `--hostname` is mandatory: a bookmark without a host is meaningless and would
/// quietly write an empty string that the GUI cannot open.
#[test]
fn add_requires_hostname() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "a"]);
    assert_eq!(code(&o), 2, "without `--hostname` it is a usage fault = 2");
    assert!(!s.exists(), "a usage fault does not touch the disk");
}

// ── security: no path for a secret through a command argument ──────────────

/// **`--password-save` takes no value.** A password must not enter the program
/// through a command line argument: an argument is written into the shell
/// history, is visible in `ps` to every process on the machine and lives in the
/// process for as long as it runs.
///
/// `--password-save` is the only flag on this surface that carries the word
/// "password", and it is a **switch** — it records a *preference*
/// (`auth.remember`), not a secret. The test claims that a secret cannot get
/// through that path: a call with a value after the flag has to fail as a usage
/// fault, and the file has to stay the same.
///
/// The test does **not** fail on the old code merely because `bookmark` does not
/// exist — that is why it first adds a bookmark successfully and only then
/// attempts the counter-argument. Without that step "the file does not contain a
/// secret" would pass on an empty directory, and "the exit is 2" would pass on
/// "unknown command".
#[test]
fn password_save_takes_no_value() {
    let s = Store::new();
    let o = s.run(&[
        "bookmark",
        "add",
        "web",
        "--hostname",
        "10.0.0.1",
        "--password-save",
    ]);
    assert_eq!(
        code(&o),
        0,
        "a flag without a value is correct usage: {}",
        stderr(&o)
    );
    let before = s.text();
    assert!(
        before.contains("remember"),
        "`--password-save` records a preference: {before}"
    );

    const SECRET: &str = "MARKER-SECRET-CLI-456";
    let o = s.run(&[
        "bookmark",
        "add",
        "second",
        "--hostname",
        "10.0.0.2",
        "--password-save",
        SECRET,
    ]);

    assert_eq!(
        code(&o),
        2,
        "a value after `--password-save` is a usage fault, not an option: {}",
        stderr(&o)
    );
    assert_eq!(
        s.text(),
        before,
        "the file has to stay untouched: a secret must not be written to disk in any form"
    );
    let output = format!("{}{}", stdout(&o), stderr(&o));
    assert!(
        !output.contains(SECRET),
        "the fault message must not unmask the value the user entered: {output}"
    );
}

/// The default password saving policy comes from `settings.toml`
/// (`ssh.password_policy` and `ssh.save_passwords`), not from the code.
#[test]
fn the_default_policy_comes_from_the_settings() {
    let s = Store::new();
    std::fs::write(
        &s.settings,
        "[ssh]\nsave_passwords = false\npassword_policy = \"never\"\n",
    )
    .unwrap();

    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1", "--json"]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");

    assert_eq!(
        v["bookmark"]["auth"]["mode"], "never",
        "`ssh.password_policy = \"never\"` has to reach the record: {v}"
    );
    assert_eq!(
        v["bookmark"]["auth"]["remember"], false,
        "`ssh.save_passwords = false` has to reach the record: {v}"
    );

    // A second file with the opposite values: the claim is not "the code always
    // writes false".
    let s2 = Store::new();
    std::fs::write(
        &s2.settings,
        "[ssh]\nsave_passwords = true\npassword_policy = \"ask\"\n",
    )
    .unwrap();
    let o = s2.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1", "--json"]);
    let v2: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(v2["bookmark"]["auth"]["mode"], "ask", "{v2}");
    assert_eq!(v2["bookmark"]["auth"]["remember"], true, "{v2}");
}

/// Without `settings.toml` the policy is the **schema** default — the same one
/// `emt config list` prints, and the same one the documentation generated
/// from `defaults.rs` would state.
///
/// The claim does not rely on a concrete value (`always`/`true`) but on
/// **existence**: an empty `auth.mode` string would be "the field exists, carries
/// no information", and that is the worst shape of claim in a JSON contract.
#[test]
fn without_settings_the_policy_is_the_schema_default_value() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1", "--json"]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");

    let from_schema = emuterra_default_policies();
    assert_eq!(
        v["bookmark"]["auth"]["mode"], from_schema.0,
        "the default policy has to be the value from the schema: {v}"
    );
    assert_eq!(v["bookmark"]["auth"]["remember"], from_schema.1, "{v}");
}

/// The default port comes from `emuterra-sshconf::defaults::DEFAULT_SSH_PORT`,
/// not from a new `const 22` in the CLI crate.
#[test]
fn the_default_port_is_the_ssh_conf_constant() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(
        v["bookmark"]["port"],
        emuterra_sshconf::defaults::DEFAULT_SSH_PORT,
        "the default port is `DEFAULT_SSH_PORT`, not another constant in the code: {v}"
    );
}

/// Settings that **do not exist** must not be overwritten with default values —
/// `bookmark add` reads `ssh.*` for the policy, and must not change
/// `settings.toml` in the process.
#[test]
fn bookmark_add_does_not_change_the_settings() {
    let s = Store::new();
    std::fs::write(
        &s.settings,
        "[ssh]\npassword_policy = \"ask\"\n# a comment that has to survive\n",
    )
    .unwrap();
    let before = std::fs::read_to_string(&s.settings).unwrap();

    let o = s.run(&["bookmark", "add", "a", "--hostname", "10.0.0.1"]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));

    assert_eq!(
        std::fs::read_to_string(&s.settings).unwrap(),
        before,
        "`bookmark add` reads the settings, it does not write them"
    );
}

/// `emuterra-session` is not a development dependency in this test, and
/// `emuterra_sshconf` is — so the default policy values are read out of `Settings`
/// exactly the way `cmd_bookmark` does it.
fn emuterra_default_policies() -> (String, bool) {
    let s = emuterra_session::Settings::default();
    let get = |k: &str| s.get(k).cloned();
    (
        get("ssh.password_policy")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        get("ssh.save_passwords")
            .and_then(|v| v.as_bool())
            .unwrap_or_default(),
    )
}

/// Messages **to a human** use `~`; `--json` deliberately uses the full path.
///
/// `~` is shell syntax, so a script that opens the file from the JSON could not do
/// it without a shell; a message to a human, on the other hand, has to stay
/// short.
///
/// ## The `~` half runs on Unix only, and the reason is in `dirs`
///
/// This test put the store inside a **fake** home by setting `HOME` and
/// `USERPROFILE`. On Windows neither variable is read:
///
/// ```text
/// dirs-7.0.0/src/win.rs
///   pub fn home_dir() -> Option<PathBuf> { dirs_sys::known_folder_profile() }
/// dirs-sys-0.5.0/src/lib.rs  ->  Shell::FOLDERID_Profile
/// ```
///
/// `home_dir()` asks `SHGetKnownFolderPath`, and `Paths::resolve()` gets
/// `config_dir()` — `FOLDERID_RoamingAppData` — the same way. **There is no
/// environment variable that moves either one**, so a test cannot place the store
/// inside a fake home on Windows, and the failure was the honest consequence:
///
/// ```text
/// the message has to use `~`: No bookmarks in
///   C:\Users\RUNNER~1\AppData\Local\Temp\.tmpwi3x8Z\emuterra\bookmarks.toml
/// ```
///
/// — the store really was outside the user's profile, so the full path was the
/// correct message.
///
/// **The product's behaviour on Windows is right, and it is covered elsewhere.**
/// Both halves of the product's path come from the same API and are therefore
/// spelled identically, so `%APPDATA%\emuterra\bookmarks.toml` **is** under
/// `%USERPROFILE%` as a prefix and is abbreviated to
/// `~/emuterra/bookmarks.toml`. The rule itself is tested on both platforms by
/// `emuterra-fsutil`'s `display_path`, whose `home()` is `cfg!(windows)` inside one
/// test body and which asserts `~/Documents/settings.toml` — the `\` → `/`
/// replacement in the rule exists for exactly this — so that test does execute
/// on the Windows runner.
#[test]
fn messages_have_a_tilde_and_json_has_the_full_path() {
    let home = tempfile::tempdir().unwrap();
    let cfg = home.path().join("emuterra");
    std::fs::create_dir_all(&cfg).unwrap();
    let bookmarks = cfg.join("bookmarks.toml");
    let settings = cfg.join("settings.toml");
    let h = home.path().display().to_string();

    let empty = cli()
        .args([
            "bookmark",
            "ls",
            "--bookmarks",
            bookmarks.to_str().unwrap(),
            "--config",
            settings.to_str().unwrap(),
        ])
        .env("NO_COLOR", "1")
        .env("HOME", &h)
        .env("USERPROFILE", &h)
        .output()
        .expect("emuterra starts");
    let txt = format!("{}{}", stdout(&empty), stderr(&empty));
    // Unix only — see the doc comment. The fake home below is made of environment
    // variables that Windows does not read, and the store really is outside the
    // user's profile there, so asserting `~` would be asserting a falsehood.
    #[cfg(unix)]
    {
        assert!(txt.contains("~/"), "the message has to use `~`: {txt}");
        assert!(
            !txt.contains(&h),
            "the full path is still in the message: {txt}"
        );
    }
    #[cfg(windows)]
    let _ = &txt;

    let write = cli()
        .args([
            "bookmark",
            "add",
            "web",
            "--hostname",
            "10.0.0.1",
            "--bookmarks",
            bookmarks.to_str().unwrap(),
            "--config",
            settings.to_str().unwrap(),
        ])
        .env("NO_COLOR", "1")
        .env("HOME", &h)
        .env("USERPROFILE", &h)
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&write), 0, "add: {}", stderr(&write));
    let txt = format!("{}{}", stdout(&write), stderr(&write));
    #[cfg(unix)]
    {
        assert!(
            txt.contains("~/"),
            "the write message has to use `~`: {txt}"
        );
        assert!(
            !txt.contains(&h),
            "the full path is in the write message: {txt}"
        );
    }
    #[cfg(windows)]
    let _ = &txt;

    // JSON: the same path, without `~`.
    let j = cli()
        .args([
            "bookmark",
            "add",
            "db",
            "--hostname",
            "10.0.0.2",
            "--json",
            "--bookmarks",
            bookmarks.to_str().unwrap(),
            "--config",
            settings.to_str().unwrap(),
        ])
        .env("NO_COLOR", "1")
        .env("HOME", &h)
        .env("USERPROFILE", &h)
        .output()
        .expect("emuterra starts");
    let output = stdout(&j);
    assert!(
        json_carries(&output, &bookmarks),
        "a message that goes into JSON has to carry the full path a script can open: {output}"
    );
}

/// The design's "a Legacy toggle", the shell's half: `--legacy-algorithms`
/// writes the host's own `legacy_algorithms`. `--legacy-algorithms` writes the
/// host's own `legacy_algorithms`.
///
/// ## Why it is the same answer as the window's switch
///
/// Because the weak algorithms are the **host's** fact, and the fact lives in
/// the bookmark on both sides.
#[test]
fn the_legacy_flag_writes_the_hosts_own_answer() {
    let s = Store::new();

    let o = s.run(&["bookmark", "add", "web", "--hostname", "10.0.0.1"]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));
    assert_eq!(
        s.doc()["bookmark"][0]["legacy_algorithms"].as_bool(),
        Some(false),
        "a bookmark without the flag does not ask for the weak algorithms: {:?}",
        s.doc()
    );

    let o = s.run(&[
        "bookmark",
        "add",
        "old",
        "--hostname",
        "10.0.0.2",
        "--legacy-algorithms",
    ]);
    assert_eq!(code(&o), 0, "add --legacy-algorithms: {}", stderr(&o));
    let doc = s.doc();
    let old = doc["bookmark"]
        .as_array()
        .and_then(|a| a.iter().find(|b| b["name"].as_str() == Some("old")))
        .expect("the second bookmark is there");
    assert_eq!(
        old["legacy_algorithms"].as_bool(),
        Some(true),
        "the flag writes the host's own answer: {doc:?}"
    );
}

/// `bookmark edit` changes **only** the field that was named.
///
/// The claim is about the **other** fields: a note that is not lost because
/// the port was changed, and a folder that is not emptied because the user
/// was given. The record is loaded, the named fields are written over it, and
/// the whole record goes back through the store's one writer.
#[test]
fn bookmark_edit_changes_only_the_named_field() {
    let s = Store::new();
    s.run(&[
        "bookmark",
        "add",
        "web",
        "--hostname",
        "192.0.2.10",
        "--user",
        "root",
        "--port",
        "22",
        "--group",
        "PROD",
        "--note",
        "the first note",
        "--tag",
        "web",
    ]);
    let before = s.doc();
    let original = &before["bookmark"][0];

    let o = s.run(&["bookmark", "edit", "web", "--port", "2222"]);

    assert_eq!(code(&o), 0, "the edit is applied: {}", stderr(&o));
    let after = s.doc();
    let changed = &after["bookmark"][0];
    assert_eq!(
        changed["port"].as_integer(),
        Some(2222),
        "the named field is the one that changed: {after:?}"
    );
    for field in ["name", "hostname", "user", "group", "note", "tags", "alias"] {
        assert_eq!(
            changed.get(field),
            original.get(field),
            "the field `{field}` must keep its value: {after:?}"
        );
    }
}

/// `bookmark edit` of a name that is not there is **5** — the same answer
/// `bookmark rm` gives, and the same one the window's panel gives.
#[test]
fn bookmark_edit_of_a_missing_name_exits_5() {
    let s = Store::new();
    s.run(&["bookmark", "add", "web", "--hostname", "192.0.2.10"]);
    let before = s.text();

    let o = s.run(&["bookmark", "edit", "nosuch", "--port", "2222"]);

    assert_eq!(code(&o), 5, "no such bookmark = 5");
    let msg = stderr(&o);
    assert!(
        msg.contains("nosuch"),
        "the message names the asked-for name: {msg}"
    );
    assert_eq!(s.text(), before, "the file must stay untouched");
}

/// `bookmark edit` with **no** field named is a usage fault, and nothing is
/// written.
///
/// A command that changed nothing and said it had changed something would be a
/// lie; the fix is in the command line, so the exit code is `2`.
#[test]
fn bookmark_edit_without_a_field_is_a_usage_fault() {
    let s = Store::new();
    s.run(&["bookmark", "add", "web", "--hostname", "192.0.2.10"]);
    let before = s.text();

    let o = s.run(&["bookmark", "edit", "web"]);

    assert_eq!(code(&o), 2, "nothing to change = 2");
    assert_eq!(s.text(), before, "the file must stay untouched");
}

/// A blank name is a usage fault (exit 2) and writes nothing.
#[test]
fn a_blank_bookmark_name_is_refused_with_exit_2() {
    let s = Store::new();
    for name in ["", "   "] {
        let o = s.run(&["add", name, "--hostname", "x"]);
        assert_eq!(code(&o), 2, "name {name:?}: {}", stderr(&o));
        assert!(!s.bookmarks.exists(), "nothing was written");
    }
}

/// `emt bookmark restore` puts the newest backup that parses
/// back, keeps the damaged file and rotates nothing; a damaged file's error points at it.
#[test]
fn restore_brings_back_the_newest_good_backup_and_keeps_the_damaged_file() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "web-1", "--hostname", "192.0.2.10"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let good = s.text();
    std::fs::write(s.bookmarks.with_extension("toml.1"), &good).unwrap();
    std::fs::write(&s.bookmarks, "bookmark = [\n").unwrap();

    // The damaged file's own error says what to do.
    let o = s.run(&["bookmark", "ls"]);
    assert_eq!(code(&o), 8);
    assert!(
        stderr(&o).contains("emt bookmark restore"),
        "{}",
        stderr(&o)
    );

    let o = s.run(&["bookmark", "restore"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("restored from"), "{}", stdout(&o));
    assert_eq!(s.text(), good);
    let kept: Vec<_> = std::fs::read_dir(s.bookmarks.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".broken-"))
        .collect();
    assert_eq!(kept.len(), 1, "the damaged file is kept aside");
    assert_eq!(
        std::fs::read_to_string(kept[0].path()).unwrap(),
        "bookmark = [\n"
    );
    let o = s.run(&["bookmark", "ls"]);
    assert_eq!(code(&o), 0);
}

#[test]
fn restore_without_a_usable_backup_is_8_and_changes_nothing() {
    let s = Store::new();
    std::fs::write(&s.bookmarks, "bookmark = [\n").unwrap();
    let o = s.run(&["bookmark", "restore"]);
    assert_eq!(code(&o), 8);
    assert!(stderr(&o).contains("no backup"), "{}", stderr(&o));
    assert_eq!(s.text(), "bookmark = [\n");
    let o = s.run(&["bookmark", "restore", "--from", "3"]);
    assert_eq!(code(&o), 8);
}

#[test]
fn restore_help_names_the_backup_and_the_kept_file() {
    let o = run(&["bookmark", "restore", "--help"]);
    assert_eq!(code(&o), 0);
    let t = stdout(&o);
    assert!(t.contains("--from"), "{t}");
    assert!(t.contains("broken"), "{t}");
}

/// `--identity-file` on `add` and `edit` stores the path as written (the `~/`
/// stays), `ls --json` shows it, and `--no-identity-file` clears it.
#[test]
fn identity_file_is_set_shown_and_cleared() {
    let s = Store::new();
    let o = s.run(&[
        "bookmark",
        "add",
        "keyed",
        "--hostname",
        "192.0.2.90",
        "--identity-file",
        "~/keys/demo_ed25519",
    ]);
    assert_eq!(code(&o), 0, "add: {}", stderr(&o));
    assert_eq!(
        s.doc()["bookmark"][0]["identity_file"].as_str(),
        Some("~/keys/demo_ed25519"),
        "{}",
        s.text()
    );

    let ls = |s: &Store| -> serde_json::Value {
        let o = s.run(&["bookmark", "ls", "--json"]);
        serde_json::from_str::<serde_json::Value>(&stdout(&o)).expect("valid JSON")[0].clone()
    };
    assert_eq!(ls(&s)["identity_file"], "~/keys/demo_ed25519");

    let o = s.run(&["bookmark", "edit", "keyed", "--identity-file", "/k/other"]);
    assert_eq!(code(&o), 0, "edit: {}", stderr(&o));
    assert_eq!(ls(&s)["identity_file"], "/k/other");

    let o = s.run(&["bookmark", "edit", "keyed", "--no-identity-file"]);
    assert_eq!(code(&o), 0, "clear: {}", stderr(&o));
    assert!(ls(&s)["identity_file"].is_null(), "{}", ls(&s));
    assert!(!s.text().contains("identity_file"), "{}", s.text());
}

/// A bookmark without a key says `null`, and a note-only edit keeps the key.
#[test]
fn identity_file_null_by_default_and_kept_by_other_edits() {
    let s = Store::new();
    let o = s.run(&["bookmark", "add", "plain", "--hostname", "192.0.2.91"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let o = s.run(&["bookmark", "ls", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert!(v[0]["identity_file"].is_null(), "{v}");

    let o = s.run(&["bookmark", "edit", "plain", "--identity-file", "/k/a"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let o = s.run(&["bookmark", "edit", "plain", "--note", "x"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(
        s.doc()["bookmark"][0]["identity_file"].as_str(),
        Some("/k/a")
    );
}

/// An empty path is a usage fault and nothing is written.
#[test]
fn identity_file_empty_is_usage() {
    let s = Store::new();
    let o = s.run(&[
        "bookmark",
        "add",
        "e",
        "--hostname",
        "192.0.2.92",
        "--identity-file",
        " ",
    ]);
    assert_eq!(code(&o), 2, "{}", stderr(&o));
    assert!(!s.exists());
}

/// A `.pub` identity path is the public half: with a private sibling the
/// sibling is stored; without one the command is a usage fault.
#[test]
fn a_pub_identity_file_is_swapped_for_its_private_sibling_or_refused() {
    let s = Store::new();
    let dir = std::env::temp_dir().join(format!("emuterra-pubpick-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let private = dir.join("id_demo");
    let public = dir.join("id_demo.pub");
    std::fs::write(&private, "throwaway").unwrap();
    std::fs::write(&public, "throwaway").unwrap();
    let o = s.run(&[
        "bookmark",
        "add",
        "swap",
        "--hostname",
        "192.0.2.93",
        "--identity-file",
        public.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(
        s.doc()["bookmark"][0]["identity_file"].as_str(),
        Some(private.to_str().unwrap()),
        "{}",
        s.text()
    );
    assert!(stderr(&o).contains("id_demo"), "{}", stderr(&o));

    std::fs::remove_file(&private).unwrap();
    let o = s.run(&[
        "bookmark",
        "edit",
        "swap",
        "--identity-file",
        public.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 2, "{}", stderr(&o));
    assert!(stderr(&o).contains("public key (.pub)"), "{}", stderr(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`--strict-host-key-checking`** — the shell's half of *Edit session*'s
/// *Host key checking* select: `add` and `edit` write the override in
/// `ssh_config(5)`'s word, `ls --json` prints it (`inherit` when there is
/// none), `inherit` removes it, and a fifth word is a usage fault that writes
/// nothing.
#[test]
fn strict_host_key_checking_is_set_shown_and_cleared() {
    let s = Store::new();
    let json_of = |s: &Store| {
        let o = s.run(&["bookmark", "ls", "--json"]);
        let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
        v.as_array()
            .expect("an array")
            .iter()
            .find(|b| b["name"] == "web-1")
            .expect("web-1")["strict_host_key_checking"]
            .clone()
    };

    let o = s.run(&["bookmark", "add", "web-1", "--hostname", "192.0.2.10"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(json_of(&s), "inherit", "no override by default");
    assert!(!s.text().contains("strict_host_key_checking"));

    let o = s.run(&[
        "bookmark",
        "add",
        "db-1",
        "--hostname",
        "192.0.2.11",
        "--strict-host-key-checking",
        "accept-new",
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(s
        .text()
        .contains("strict_host_key_checking = \"accept-new\""));

    let o = s.run(&[
        "bookmark",
        "edit",
        "web-1",
        "--strict-host-key-checking",
        "no",
    ]);
    assert_eq!(
        code(&o),
        0,
        "naming only this flag is a change: {}",
        stderr(&o)
    );
    assert_eq!(json_of(&s), "no");

    let before = s.text();
    let o = s.run(&[
        "bookmark",
        "edit",
        "web-1",
        "--strict-host-key-checking",
        "sometimes",
    ]);
    assert_eq!(code(&o), 2, "an unknown word is a usage fault");
    assert!(stderr(&o).contains("sometimes"), "{}", stderr(&o));
    assert_eq!(s.text(), before, "nothing was written");

    let o = s.run(&[
        "bookmark",
        "edit",
        "web-1",
        "--strict-host-key-checking",
        "inherit",
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(json_of(&s), "inherit", "inherit removes the override");
}
