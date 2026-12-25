//! `emt import` and `emt hosts --all`.
//!
//! The claims are about **bytes and exit codes**: the file the command writes,
//! the text it prints and the code it leaves behind. A command that prints the
//! right thing and exits with the wrong code is a different program to a
//! script.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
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

/// A config with three hosts in two groups, and the paths the command needs.
///
/// The two paths are in the **same** directory on purpose: the command reads
/// `settings.toml` for the lock policy and writes `bookmarks.toml` beside it,
/// and a test that put them apart would not be testing the product.
fn a_scratch() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    let config = ssh.join("config");
    std::fs::write(
        &config,
        "# PROD\nHost web\n  HostName web.example\n  User deploy\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\nHost *\n  StrictHostKeyChecking no\n",
    )
    .unwrap();
    let bookmarks = ssh.join("bookmarks.toml");
    (d, config, bookmarks)
}

/// The command line every test uses: the config and the bookmarks, explicitly.
fn cmd<'a>(config: &'a Path, bookmarks: &'a Path, args: &[&'a str]) -> Vec<String> {
    let mut v: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    v.push("--ssh-config".into());
    v.push(config.display().to_string());
    v.push("--bookmarks".into());
    v.push(bookmarks.display().to_string());
    v
}

fn run_cmd(config: &Path, bookmarks: &Path, args: &[&str]) -> Output {
    let argv = cmd(config, bookmarks, args);
    let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    run(&refs)
}

/// The bookmark store as TOML, read from the file.
fn the_bookmarks(bookmarks: &Path) -> toml::Table {
    toml::from_str(&std::fs::read_to_string(bookmarks).expect("the file is there"))
        .expect("the file is TOML")
}

/// The import writes one bookmark per alias — and **no copied values**, so the
/// config stays the source of the values it sets.
#[test]
fn the_import_writes_one_bookmark_per_alias_and_copies_nothing() {
    let (_d, config, bookmarks) = a_scratch();

    let o = run_cmd(&config, &bookmarks, &["import", "web", "db"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(
        stdout(&o).contains("imported 2 hosts"),
        "the command says what it did: {}",
        stdout(&o)
    );

    let doc = the_bookmarks(&bookmarks);
    let list = doc["bookmark"].as_array().expect("two bookmarks");
    assert_eq!(list.len(), 2);
    let web = list
        .iter()
        .find(|b| b["name"].as_str() == Some("web"))
        .expect("`web`");
    assert_eq!(
        web["alias"].as_str(),
        Some("web"),
        "the bookmark points at the config alias: {web:?}"
    );
    assert_eq!(
        web["hostname"].as_str(),
        Some(""),
        "and it copies no hostname: {web:?}"
    );
    assert_eq!(web["user"].as_str(), Some(""));
    assert_eq!(web["port"].as_integer(), Some(0));
    assert_eq!(
        web["group"].as_str(),
        Some("PROD"),
        "the group is the config's own column-0 group: {web:?}"
    );
}

/// The group can be **named**, and it wins over the config's.
#[test]
fn the_group_can_be_named() {
    let (_d, config, bookmarks) = a_scratch();

    let o = run_cmd(&config, &bookmarks, &["import", "web", "--group", "MINE"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let doc = the_bookmarks(&bookmarks);
    let web = &doc["bookmark"].as_array().expect("one bookmark")[0];
    assert_eq!(web["group"].as_str(), Some("MINE"));
}

/// Importing again changes **nothing** — and the claim is on the **bytes**.
///
/// The exit code is `0`: there was nothing to do, and that is not a failure.
#[test]
fn importing_again_changes_nothing_and_says_so() {
    let (_d, config, bookmarks) = a_scratch();

    let first = run_cmd(&config, &bookmarks, &["import", "web"]);
    assert_eq!(code(&first), 0, "stderr: {}", stderr(&first));
    let bytes = std::fs::read(&bookmarks).expect("the file is there");

    let second = run_cmd(&config, &bookmarks, &["import", "web"]);
    assert_eq!(code(&second), 0, "stderr: {}", stderr(&second));
    assert!(
        stderr(&second).contains("nothing to import"),
        "the command says that there was nothing to do: {}",
        stderr(&second)
    );
    assert_eq!(
        bytes,
        std::fs::read(&bookmarks).expect("the file is there"),
        "the file has to be byte for byte what it was"
    );
}

/// An alias that is not a host of the config is a **usage** fault — exit 2.
#[test]
fn an_unknown_alias_is_a_usage_fault() {
    let (_d, config, bookmarks) = a_scratch();

    let o = run_cmd(&config, &bookmarks, &["import", "nope"]);
    assert_eq!(code(&o), 2, "stderr: {}", stderr(&o));
    assert!(
        stderr(&o).contains("nope"),
        "the message names the alias: {}",
        stderr(&o)
    );
    assert!(
        !bookmarks.exists(),
        "and nothing was written: the fault came before the first write"
    );
}

/// Two of three, with the third unknown: **nothing** is written.
///
/// The order matters — a command that imports two and then refuses the third
/// has done half of what was asked in an order nobody asked for.
#[test]
fn an_unknown_alias_stops_the_whole_import() {
    let (_d, config, bookmarks) = a_scratch();

    let o = run_cmd(&config, &bookmarks, &["import", "web", "nope"]);
    assert_eq!(code(&o), 2, "stderr: {}", stderr(&o));
    assert!(
        !bookmarks.exists(),
        "the good alias was not imported either: the command refuses before it \
         writes anything"
    );
}

/// The JSON form: the imported and the skipped, and the file.
#[test]
fn the_json_form_names_the_file_and_what_happened() {
    let (_d, config, bookmarks) = a_scratch();

    let o = run_cmd(&config, &bookmarks, &["import", "web", "--json"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(v["imported"][0], "web");
    assert_eq!(v["skipped"].as_array().expect("a list").len(), 0);
    assert!(v["path"].is_string(), "the file is named: {v}");
}

/// `emt hosts --all` lists the config's hosts **and** the bookmarks, and
/// every row says which file it is from.
#[test]
fn hosts_all_lists_the_config_and_the_bookmarks_with_their_source() {
    let (_d, config, bookmarks) = a_scratch();
    let o = run_cmd(&config, &bookmarks, &["hosts", "--all", "--json"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v.as_array().expect("an array of hosts");
    let source_of = |alias: &str| -> String {
        arr.iter()
            .find(|h| h["alias"] == alias)
            .unwrap_or_else(|| panic!("{alias} is in the list: {v}"))["source"]
            .as_str()
            .expect("a source")
            .to_string()
    };
    assert_eq!(source_of("web"), "config");
    assert!(
        arr.iter()
            .all(|h| h["origin"].as_str().is_some_and(|o| o.contains(':'))),
        "every config row names the file and the line it comes from: {v}"
    );
    // The config's own column-0 group — the same group the sidebar shows.
    let group_of = |alias: &str| -> Option<String> {
        arr.iter()
            .find(|h| h["alias"] == alias && h["source"] == "config")
            .and_then(|h| h["group"].as_str().map(str::to_string))
    };
    assert_eq!(
        group_of("web").as_deref(),
        Some("PROD"),
        "the config's group is in the row: {v}"
    );
    assert_eq!(group_of("k3s-1").as_deref(), Some("DEV"));

    // Now a bookmark, and the row for it.
    let o = run_cmd(&config, &bookmarks, &["import", "web"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let o = run_cmd(&config, &bookmarks, &["hosts", "--all", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v.as_array().expect("an array of hosts");
    let sources: Vec<&str> = arr
        .iter()
        .map(|h| h["source"].as_str().expect("a source"))
        .collect();
    assert!(
        sources.contains(&"bookmark"),
        "the bookmark is in the list too: {v}"
    );
}

/// Without `--all`, the command is still the **config's** list — the change
/// moved the **sidebar**, not the CLI.
#[test]
fn hosts_without_all_is_still_the_configs_list() {
    let (_d, config, bookmarks) = a_scratch();
    let o = run_cmd(&config, &bookmarks, &["hosts", "web", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v.as_array().expect("an array of hosts");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["alias"], "web");
    assert_eq!(arr[0]["source"], "config");
}
