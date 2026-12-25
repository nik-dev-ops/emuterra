//! Small command-line behaviours: warnings, hints, JSON faults and notes.
//!
//! Each test runs the real binary against its own temporary profile.

#![cfg(feature = "trust")]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    let mut c = crate::test_profile::cli();
    c.env("NO_COLOR", "1").env_remove("EMUTERRA_SSH_CONFIG");
    c
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn run_with_stdin(mut c: Command, input: &str) -> Output {
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// A host that is nowhere is warned about, a known one is not, and
/// the usage line names `-L | -R | -D`.
#[test]
fn tunnel_add_warns_about_an_unknown_host_and_the_usage_names_the_kind() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("ssh_config");
    std::fs::write(&cfg, "Host web-1\n  HostName 192.0.2.10\n").unwrap();
    let add = |host: &str, name: &str| {
        bin()
            .args(["tunnel", "add", "--name", name, "-L", "5556:db:5432", host])
            .arg("--ssh-config")
            .arg(&cfg)
            .arg("--config")
            .arg(d.path().join("settings.toml"))
            .arg("--bookmarks")
            .arg(d.path().join("bookmarks.toml"))
            .output()
            .unwrap()
    };
    let o = add("ghost", "t1");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("`ghost` is not a host"),
        "{}",
        text(&o.stderr)
    );
    let o = add("web-1", "t2");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("warning"), "{}", text(&o.stderr));

    let help = bin().args(["tunnel", "add", "--help"]).output().unwrap();
    assert!(
        text(&help.stdout).contains("(-L | -R | -D)"),
        "{}",
        text(&help.stdout)
    );

    let o = bin()
        .args(["tunnel", "add", "--name", "x", "5556:db:5432", "web-1"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(
        text(&o.stderr).contains("say which kind"),
        "{}",
        text(&o.stderr)
    );
}

/// The export's hint names `--passphrase-stdin`; a vault made from
/// one stdin line says the confirmation line is missing; `vault status` needs
/// no terminal.
#[test]
fn the_secret_hints_name_the_right_flag_and_status_needs_no_terminal() {
    let d = tempfile::tempdir().unwrap();
    let profile = |c: &mut Command| {
        c.arg("--config")
            .arg(d.path().join("settings.toml"))
            .arg("--bookmarks")
            .arg(d.path().join("bookmarks.toml"))
            .arg("--ssh-config")
            .arg(d.path().join("ssh_config"))
            .arg("--vault")
            .arg(d.path().join("vault.dat"));
    };
    std::fs::write(d.path().join("ssh_config"), "").unwrap();

    let mut c = bin();
    c.args(["export", "--format", "emuterra"])
        .arg(d.path().join("out.emtexport"));
    profile(&mut c);
    let o = run_with_stdin(c, "");
    assert!(
        text(&o.stderr).contains("--passphrase-stdin"),
        "{}",
        text(&o.stderr)
    );
    assert!(
        !text(&o.stderr).contains("say --stdin"),
        "{}",
        text(&o.stderr)
    );

    // One line on `--stdin` for a vault that has to be created.
    let mut c = bin();
    c.args(["vault", "init", "--stdin"]);
    profile(&mut c);
    let o = run_with_stdin(c, "master-password\n");
    assert_ne!(o.status.code(), Some(0));
    assert!(
        text(&o.stderr).contains("stdin ended before the confirmation line"),
        "{}",
        text(&o.stderr)
    );
    assert!(
        !text(&o.stderr).contains("do not match"),
        "{}",
        text(&o.stderr)
    );

    // Two lines make it; `status` then answers with no terminal and no flag.
    let mut c = bin();
    c.args(["vault", "init", "--stdin"]);
    profile(&mut c);
    let o = run_with_stdin(c, "master-password\nmaster-password\n");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let mut c = bin();
    c.args(["vault", "status"]);
    profile(&mut c);
    let o = run_with_stdin(c, "");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(
        text(&o.stdout).contains("exists  yes"),
        "{}",
        text(&o.stdout)
    );
    assert!(text(&o.stdout).contains("locked"), "{}", text(&o.stdout));
}

/// `crash show` and `crash draft` take the name `crash ls` lists,
/// and `licenses` prints the full path.
#[test]
fn crash_names_work_and_licenses_prints_the_full_path() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let crashes = data.join("emuterra").join("crashes");
    std::fs::create_dir_all(&crashes).unwrap();
    std::fs::write(crashes.join("crash-1.txt"), "version: x\nline two\n").unwrap();
    let profile = |args: &[&str]| {
        bin()
            .args(args)
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("XDG_DATA_HOME", &data)
            .output()
            .unwrap()
    };
    // Windows locates the data directory through the Known Folder API, which
    // ignores XDG_DATA_HOME: there the directory and the full file path are
    // given; the bare-name lookup is covered on Unix.
    let dir_arg = crashes.to_string_lossy().into_owned();
    let file_arg = crashes.join("crash-1.txt").to_string_lossy().into_owned();
    let (ls, name): (Vec<&str>, &str) = if cfg!(windows) {
        (vec!["crash", "ls", "--dir", &dir_arg], &file_arg)
    } else {
        (vec!["crash", "ls"], "crash-1.txt")
    };
    let o = profile(&ls);
    assert!(
        text(&o.stdout).contains("crash-1.txt"),
        "{}{}",
        text(&o.stdout),
        text(&o.stderr)
    );
    let o = profile(&["crash", "show", name]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("line two"), "{}", text(&o.stdout));
    let o = profile(&["crash", "draft", name]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));

    let here = tempfile::tempdir().unwrap();
    std::fs::write(
        here.path().join("THIRD-PARTY-NOTICES.txt"),
        "crate: serde 1.0 | MIT\n",
    )
    .unwrap();
    let o = bin()
        .arg("licenses")
        .current_dir(here.path())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let first = text(&o.stdout).lines().next().unwrap().to_string();
    assert!(
        first.ends_with("THIRD-PARTY-NOTICES.txt") && first.len() > "THIRD-PARTY-NOTICES.txt".len(),
        "{first}"
    );
}

/// With `--json` a failure is one `{"error":{"code","message"}}`
/// object on stdout with the same exit code; a usage fault too; a command with
/// no JSON form says so once on stderr; a success is untouched.
#[test]
fn json_failures_are_one_object_with_the_same_exit_code() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("c"), "Host a\n  HostName 192.0.2.1\n").unwrap();
    let run = |args: &[&str]| {
        bin()
            .arg("--json")
            .arg("--ssh-config")
            .arg(d.path().join("c"))
            .arg("--bookmarks")
            .arg(d.path().join("b.toml"))
            .arg("--config")
            .arg(d.path().join("s.toml"))
            .args(args)
            .output()
            .unwrap()
    };
    let o = run(&["show", "ghost"]);
    assert_eq!(o.status.code(), Some(5), "{}", text(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("one JSON object");
    assert_eq!(v["error"]["code"], 5);
    assert!(
        v["error"]["message"].as_str().unwrap().contains("ghost"),
        "{v}"
    );
    assert!(
        text(&o.stderr).contains("no host named"),
        "the text is still on stderr"
    );

    let o = run(&["nosuchcommand"]);
    assert_eq!(o.status.code(), Some(2));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("one JSON object");
    assert_eq!(v["error"]["code"], 2);

    // A success is the command's own document, not wrapped.
    let o = run(&["hosts"]);
    assert_eq!(o.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v.is_array(), "{v}");

    // `exec` has no JSON form: one note on stderr.
    let o = run(&["exec", "ghost", "true"]);
    assert!(
        text(&o.stderr).contains("`exec` has no JSON form; --json is ignored"),
        "{}",
        text(&o.stderr)
    );
}

/// The keyring note is one plain sentence (no raw D-Bus text)
/// unless `-v`; `docs` and the default user are covered in their own tests.
#[test]
fn the_keychain_note_is_plain() {
    let d = tempfile::tempdir().unwrap();
    let o = bin()
        .args(["secret", "ls"])
        .arg("--vault")
        .arg(d.path().join("vault.dat"))
        .arg("--config")
        .arg(d.path().join("s.toml"))
        .arg("--bookmarks")
        .arg(d.path().join("b.toml"))
        .arg("--ssh-config")
        .arg(d.path().join("c"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let err = text(&o.stderr);
    if err.contains("keychain") || err.contains("keyring") {
        assert!(
            !err.contains("zbus") && !err.contains("Platform failure"),
            "{err}"
        );
        assert!(
            err.contains("no system keychain (Secret Service) is running; using the vault at"),
            "{err}"
        );
    }
}

/// A host with no `User` shows the local user, as OpenSSH does.
#[test]
fn a_host_without_a_user_shows_the_local_user() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("c"), "Host a\n  HostName 192.0.2.1\n").unwrap();
    let o = bin()
        .args(["--json", "hosts", "--ssh-config"])
        .arg(d.path().join("c"))
        .env("USER", "tine")
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).expect("JSON");
    assert_eq!(v[0]["user"], "tine", "{v}");
}

/// A `transfers.json` of a newer version is ignored with one
/// note and kept on disk, not a failure and not overwritten.
#[test]
fn a_newer_transfers_journal_is_ignored_with_a_note_and_kept() {
    let d = tempfile::tempdir().unwrap();
    let journal = d.path().join("transfers.json");
    let bytes = br#"{"v":3,"tasks":[]}"#;
    std::fs::write(&journal, bytes).unwrap();
    std::fs::write(d.path().join("c"), "Host a\n  HostName 192.0.2.1\n").unwrap();
    std::fs::write(
        d.path().join("s.toml"),
        format!(
            "transfer.journal_path = \"{}\"\n",
            journal.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    let o = bin()
        .arg("--ssh-config")
        .arg(d.path().join("c"))
        .arg("--config")
        .arg(d.path().join("s.toml"))
        .args(["transfer", "ls"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(
        text(&o.stderr).matches("version 3").count(),
        1,
        "{}",
        text(&o.stderr)
    );
    assert_eq!(std::fs::read(&journal).unwrap(), bytes);
}

/// A bookmark whose name holds an emoji (two columns wide)
/// keeps its row aligned — the columns are padded by display width.
#[test]
fn bookmark_list_aligns_columns_by_display_width() {
    use unicode_width::UnicodeWidthStr;
    let d = tempfile::tempdir().unwrap();
    let bookmarks = d.path().join("bookmarks.toml");
    let cfg = d.path().join("ssh_config");
    std::fs::write(&cfg, "").unwrap();
    for (name, host) in [("web-1", "192.0.2.10"), ("🚀 rocket", "192.0.2.11")] {
        let o = bin()
            .args(["bookmark", "add", name, "--hostname", host])
            .arg("--bookmarks")
            .arg(&bookmarks)
            .arg("--ssh-config")
            .arg(&cfg)
            .arg("--config")
            .arg(d.path().join("settings.toml"))
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    }
    let o = bin()
        .args(["bookmark", "ls"])
        .arg("--bookmarks")
        .arg(&bookmarks)
        .arg("--ssh-config")
        .arg(&cfg)
        .arg("--config")
        .arg(d.path().join("settings.toml"))
        .output()
        .unwrap();
    let out = text(&o.stdout);
    let col = |line: &str| {
        let at = line.find("192.0.2.").expect("a hostname column");
        UnicodeWidthStr::width(&line[..at])
    };
    let widths: Vec<usize> = out
        .lines()
        .filter(|l| l.contains("192.0.2."))
        .map(col)
        .collect();
    assert_eq!(widths.len(), 2, "{out}");
    assert_eq!(
        widths[0], widths[1],
        "the hostname column is ragged:\n{out}"
    );
}

/// CODE-B-14: under `--json` a failure keeps its plain text on stderr on every
/// platform, both when the command printed it itself (`show ghost`) and when
/// it came back as an `Output` (`ai key set` with a bad name, or `ai` in a
/// build without the feature).
#[test]
fn a_failed_output_under_json_keeps_the_plain_text_on_stderr() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("c"), "Host a\n  HostName 192.0.2.1\n").unwrap();
    for args in [
        vec!["show", "ghost"],
        vec!["ai", "key", "set", "bad.name", "anthropic"],
    ] {
        let o = bin()
            .arg("--json")
            .arg("--ssh-config")
            .arg(d.path().join("c"))
            .arg("--bookmarks")
            .arg(d.path().join("b.toml"))
            .arg("--config")
            .arg(d.path().join("s.toml"))
            .args(&args)
            .output()
            .unwrap();
        assert_ne!(o.status.code(), Some(0), "{args:?} fails");
        let v: serde_json::Value =
            serde_json::from_slice(&o.stdout).expect("stdout is one JSON object");
        assert!(v["error"]["message"].is_string(), "{args:?}: {v}");
        let err = text(&o.stderr);
        assert!(
            !err.trim().is_empty() && !err.trim_start().starts_with('{'),
            "{args:?}: the plain text is still on stderr, got {err:?}"
        );
    }
}
