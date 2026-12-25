//! `emt import --from …` — the import of the **other programs**, as a
//! script sees it.
//!
//! The claims are about **bytes and exit codes**: the file the command writes,
//! the text it prints and the code it leaves behind. **nothing is written
//! without the hosts being named or `--all` being given**.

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

/// The fixture directory of the importers.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("importers")
}

/// A scratch directory with an ssh config and a bookmarks file, the two files
/// the command needs.
fn a_scratch() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    let config = ssh.join("config");
    std::fs::write(&config, "Host web\n  HostName web.example\n").unwrap();
    let bookmarks = ssh.join("bookmarks.toml");
    (d, config, bookmarks)
}

/// The command line every test uses.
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

/// The names of the bookmarks in the store.
fn bookmark_names(bookmarks: &Path) -> Vec<String> {
    the_bookmarks(bookmarks)
        .get("bookmark")
        .and_then(|b| b.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|b| b.get("name").and_then(|n| n.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// The command **lists** what it found and writes **nothing**.
#[test]
fn the_command_lists_the_hosts_and_writes_nothing() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("web-1"), "{text}");
    assert!(text.contains("192.0.2.10"), "{text}");
    assert!(
        !bookmarks.exists(),
        "nothing is written without the hosts being named: {}",
        stdout(&out)
    );
    assert!(
        stderr(&out).contains("nothing was imported"),
        "{}",
        stderr(&out)
    );
}

/// The hosts that are **not** SSH are listed as skipped, with the reason.
#[test]
fn the_command_says_what_it_skipped_and_why() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
        ],
    );
    let text = stdout(&out);
    assert!(text.contains("rdp-1"), "{text}");
    assert!(text.contains("RDP"), "{text}");
}

/// `--all` imports every host that was found.
#[test]
fn all_imports_every_host_that_was_found() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
            "--all",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let mut names = bookmark_names(&bookmarks);
    names.sort();
    assert_eq!(names, vec!["db-1".to_string(), "web-1".to_string()]);
}

/// The named hosts are imported and the others are not.
#[test]
fn the_named_hosts_are_imported_and_the_others_are_not() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
            "web-1",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert_eq!(bookmark_names(&bookmarks), vec!["web-1".to_string()]);
}

/// The bookmark of a host from another program carries the **values**.
///
/// The config's import copies nothing; this one has to copy everything,
/// because there is no config behind the host.
#[test]
fn the_bookmark_carries_the_values_of_the_host() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
            "web-1",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let doc = the_bookmarks(&bookmarks);
    let b = &doc["bookmark"][0];
    assert_eq!(b["hostname"].as_str(), Some("192.0.2.10"));
    assert_eq!(b["port"].as_integer(), Some(2222));
    assert_eq!(b["user"].as_str(), Some("root"));
    assert_eq!(b["group"].as_str(), Some("PROD"));
    assert!(
        b.get("alias").is_none(),
        "there is no config alias behind a host of another program: {b:?}"
    );
}

/// `--dry-run` writes nothing, whatever else is on the command line.
#[test]
fn a_dry_run_writes_nothing_even_with_all() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
            "--all",
            "--dry-run",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    assert!(!bookmarks.exists(), "a dry run writes nothing");
    assert!(stderr(&out).contains("dry run"), "{}", stderr(&out));
}

/// A program that does not exist is a usage fault.
#[test]
fn an_unknown_program_is_a_usage_fault() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &["import", "--from", "unknown-app", "/tmp/whatever"],
    );
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(stderr(&out).contains("putty"), "{}", stderr(&out));
}

/// A host that is not in the file is a usage fault, and **nothing** is
/// written.
#[test]
fn an_unknown_host_is_a_usage_fault_and_nothing_is_written() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
            "nowhere",
        ],
    );
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(stderr(&out).contains("nowhere"), "{}", stderr(&out));
    assert!(!bookmarks.exists(), "nothing is written");
}

/// A file that is not what it claims to be is a **configuration** fault, and
/// the message names the file.
#[test]
fn a_broken_file_names_itself() {
    let (_d, config, bookmarks) = a_scratch();
    let broken = fixtures().join("broken.rdm");
    std::fs::write(&broken, "<ArrayOfConnection><Connection>\n").unwrap();
    let out = run_cmd(
        &config,
        &bookmarks,
        &["import", "--from", "rdm", &broken.display().to_string()],
    );
    assert_eq!(code(&out), 8, "{}", stderr(&out));
    assert!(stderr(&out).contains("broken.rdm"), "{}", stderr(&out));
    assert!(!bookmarks.exists(), "nothing is written");
    std::fs::remove_file(&broken).ok();
}

/// The CSV's columns are mapped by the names in the header row.
#[test]
fn the_csv_is_imported_under_the_guessed_mapping() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "csv",
            &fixtures().join("hosts.csv").display().to_string(),
            "--all",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let doc = the_bookmarks(&bookmarks);
    let b = &doc["bookmark"][0];
    assert_eq!(b["hostname"].as_str(), Some("192.0.2.10"));
    assert_eq!(b["port"].as_integer(), Some(2222));
}

/// The mapping may be given on the command line.
#[test]
fn the_csv_mapping_may_be_given() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "csv",
            &fixtures().join("hosts.csv").display().to_string(),
            "--map",
            "host=2,port=3",
            "--all",
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let doc = the_bookmarks(&bookmarks);
    let b = &doc["bookmark"][0];
    assert_eq!(b["hostname"].as_str(), Some("192.0.2.10"));
    assert_eq!(b["port"].as_integer(), Some(2222));
    assert_eq!(b["user"].as_str(), Some(""), "the user is not mapped");
}

/// A mapping that names a column the file does not have is a usage fault.
#[test]
fn a_mapping_that_names_no_column_is_a_usage_fault() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "import",
            "--from",
            "csv",
            &fixtures().join("hosts.csv").display().to_string(),
            "--map",
            "host=9",
        ],
    );
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(!bookmarks.exists(), "nothing is written");
}

/// The config's import needs **names**; an empty list is a usage fault.
///
/// It used to be a **clap** fault (the argument was `required = true`), and
/// the argument is not required any more — `--from` takes the path in its
/// place. The rule moved into the command, and the message says what to do.
#[test]
fn an_empty_list_of_aliases_is_a_usage_fault() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(&config, &bookmarks, &["import"]);
    assert_eq!(code(&out), 2, "{}", stderr(&out));
    assert!(stderr(&out).contains("emt hosts"), "{}", stderr(&out));
    assert!(!bookmarks.exists(), "nothing is written");
}

/// The JSON form names the source, the candidates and the skipped ones.
#[test]
fn the_json_form_names_the_source_and_the_candidates() {
    let (_d, config, bookmarks) = a_scratch();
    let out = run_cmd(
        &config,
        &bookmarks,
        &[
            "--json",
            "import",
            "--from",
            "rdm",
            &fixtures().join("hosts.rdm").display().to_string(),
        ],
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("the output is JSON");
    assert_eq!(value["source"], "rdm");
    assert_eq!(value["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(value["skipped"][0]["name"], "rdp-1");
    assert!(
        value["skipped"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("RDP"),
        "{}",
        stdout(&out)
    );
}
