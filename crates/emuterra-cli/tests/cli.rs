//! The integration tests for the `emuterra` binary. They run a real process via
//! `CARGO_BIN_EXE_emt`, so they cover the output, the exit codes and the JSON
//! schema — exactly what a script and other tools see.

use std::path::Path;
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

/// The program, with the **settings of nobody**.
///
/// The program reads the settings of the **person** who runs it, and on
/// Windows there is no environment variable that moves the settings
/// directory — `dirs` asks the shell for `FOLDERID_RoamingAppData` — so a
/// test that drives the real binary reads the **machine's** settings, its
/// language included, and its answer depends on the machine the suite runs
/// on. `--config` names the settings file, and a file that is **not there**
/// is the defaults.
fn run_isolated(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
        .output()
        .expect("emuterra starts")
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// A minimal ssh config that does not depend on the user's.
fn fixture_config(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let ssh = dir.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::write(
        ssh.join("config"),
        "Host *\n    StrictHostKeyChecking no\n\nHost web\n    HostName 10.0.0.1\n    User deploy\n    Port 2222\n\nHost db\n    HostName 10.0.0.2\n    User root\n    IdentityFile ~/.ssh/db_key\n",
    )
    .unwrap();
    ssh.join("config")
}

/// The names of the files in the config directory.
fn names_in_dir(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The names that are neither `settings.toml` nor an artefact of a lock or a
/// temporary file.
///
/// This is the boundary that every directory-cleanliness test really has to
/// claim. A list of "everything that remains" would be a claim about other
/// people's files (`keyring_index.toml` lives next to `settings.toml`), and it
/// would fail because of something these commands do not do.
fn without_locks_and_temporaries(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|n| n.as_str() != "settings.toml")
        .filter(|n| !n.ends_with(".lock") && !n.ends_with(".tmp"))
        .cloned()
        .collect()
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
#[test]
fn version_prints_human_and_json() {
    let o = run(&["version"]);
    assert_eq!(code(&o), 0);
    assert!(stdout(&o).starts_with("emt "), "{}", stdout(&o));

    let o = run(&["version", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert!(v["version"].is_string(), "the field `version`: {v}");
    assert!(v["schema"].is_number(), "the field `schema`: {v}");
}

#[test]
fn hosts_lists_aliases_from_config() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["hosts", "--ssh-config", cfg.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("web"), "{out}");
    assert!(out.contains("db"), "{out}");
    assert!(
        out.contains("10.0.0.1"),
        "shows the resolved hostname: {out}"
    );
    assert!(out.contains("2222"), "shows the port: {out}");
    assert!(out.contains("(1 file)"), "counts the files: {out}");
}

/// The `KEY` column shows the **key file name**, not the full path.
///
/// Without this claim a regression that prints the whole path (`~/.ssh/db_key`
/// instead of `db_key`) would pass every test in the workspace: `key_summary`
/// was the only place that rejected the path and it had no assertion at all. That
/// is why the claim goes in two steps — a positive one (`db_key` is there) and a
/// **discriminating** one (`/.ssh/db_key` is not), because only the first does not
/// tell `db_key` apart from `~/.ssh/db_key`.
#[test]
fn hosts_shows_the_key_file_name_not_the_full_path() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["hosts", "--ssh-config", cfg.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.contains("db_key"),
        "the key file names have to be in the list: {out}"
    );
    assert!(
        !out.contains("/.ssh/db_key"),
        "the KEY column shows the file name, not the path to it: {out}"
    );
}

#[test]
fn hosts_json_has_the_required_fields() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["hosts", "--ssh-config", cfg.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v.as_array().expect("an array of hosts");
    let web = arr
        .iter()
        .find(|h| h["alias"] == "web")
        .expect("host `web`");
    for field in ["alias", "hostname", "port", "user", "source", "legacy"] {
        assert!(web.get(field).is_some(), "missing field `{field}`: {web}");
    }
    assert_eq!(web["port"], 2222);
}

#[test]
fn hosts_skips_wildcard_and_negated_patterns() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c");
    std::fs::write(
        &p,
        "Host *\n    ServerAliveInterval 30\n\nHost ?edge\n    HostName 10.0.0.9\n\nHost !skipme\n    HostName 10.0.0.8\n\nHost real\n    HostName 10.0.0.7\n",
    )
    .unwrap();
    let o = run(&["hosts", "--ssh-config", p.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let arr: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    let aliases: Vec<&str> = arr
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["alias"].as_str().unwrap())
        .collect();
    assert_eq!(
        aliases,
        vec!["real"],
        "only the real aliases, without `*`, `?` and `!`"
    );
}

#[test]
fn an_alias_named_twice_is_one_row_with_the_first_obtained_values() {
    // OpenSSH merges two blocks that name the same alias and the **first
    // obtained** value wins — so the alias is one host with one set of values,
    // and the listing says so.
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c");
    std::fs::write(
        &p,
        "Host wsl\n    HostName 192.0.2.10\n    User root\n    Port 22\n\nHost wsl\n    HostName 198.51.100.10\n    User someone\n    Port 2222\n",
    )
    .unwrap();
    let o = run(&["hosts", "--ssh-config", p.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let arr: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    let rows = arr.as_array().unwrap();
    let wsl: Vec<&serde_json::Value> = rows.iter().filter(|h| h["alias"] == "wsl").collect();
    assert_eq!(
        wsl.len(),
        1,
        "one row per alias, not one row per block: {arr}"
    );
    assert_eq!(
        wsl[0]["hostname"], "192.0.2.10",
        "the first obtained host name"
    );
    assert_eq!(wsl[0]["user"], "root", "the first obtained user");
    assert_eq!(wsl[0]["port"], 22, "the first obtained port");
}

#[test]
fn hosts_filter_narrows_the_list() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&[
        "hosts",
        "web",
        "--ssh-config",
        cfg.to_str().unwrap(),
        "--json",
    ]);
    let arr: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    let arr = arr.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["alias"], "web");
}

#[test]
fn show_prints_value_with_origin_file_and_line() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["show", "web", "--ssh-config", cfg.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("web"), "{out}");
    assert!(out.contains("10.0.0.1"), "{out}");
    assert!(
        out.contains("config:"),
        "the origin has to show the file and the line: {out}"
    );
}

#[test]
fn show_unknown_alias_exits_5_with_suggestions() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["show", "webb", "--ssh-config", cfg.to_str().unwrap()]);
    assert_eq!(
        code(&o),
        5,
        "the exit has to be 5 (not found): {}",
        stdout(&o)
    );
    let err = stderr(&o);
    assert!(err.contains("web"), "a suggestion of close aliases: {err}");
}

#[test]
fn validate_exits_0_on_clean_config() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&["validate", cfg.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
}

#[test]
fn validate_exits_8_and_reports_file_line_in_json() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("bad.conf");
    std::fs::write(&p, "Host x\n    NonsenseDirective 1\n").unwrap();
    let o = run(&["validate", p.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 8, "the exit has to be 8 (invalid config)");
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v["diagnostics"]
        .as_array()
        .expect("an array of diagnostics");
    assert!(!arr.is_empty());
    let first = &arr[0];
    assert!(first["file"].is_string(), "{first}");
    assert!(first["line"].is_number(), "{first}");
    assert!(first["message"].is_string(), "{first}");
}

#[test]
fn unknown_flag_exits_2() {
    let o = run(&["hosts", "--no-such-flag-here"]);
    assert_eq!(code(&o), 2, "a usage fault = 2: {}", stderr(&o));
}

#[test]
fn config_dump_schema_lists_keys_and_defaults() {
    let o = run(&["config", "dump-schema"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("transfer.max_files"), "{out}");
    assert!(out.contains("ssh.save_passwords"), "{out}");
    assert!(out.lines().count() > 50, "the schema has all the keys");
}

/// **The theme names are in the dump**, and every one of them on the same line.
///
/// `emt config dump-schema` is the machine-readable schema, and this is the one key
/// that could not be read from it: `ui.theme`'s description was "theme name from
/// themes.toml", a file this repository has never had, so the values existed only in the
/// source and in the message a mistake produced. The assertion is on the **whole line**,
/// because a name printed under some other key would satisfy a looser one.
#[test]
fn config_dump_schema_lists_the_theme_names() {
    let o = run(&["config", "dump-schema"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    let line = out
        .lines()
        .find(|l| l.starts_with("ui.theme | "))
        .unwrap_or_else(|| panic!("the dump has no ui.theme line:\n{out}"));
    for name in [
        "emuterra-dark",
        "emuterra-light",
        "solarized",
        "dracula",
        "one-dark",
        "emuterra-classic",
    ] {
        assert!(line.contains(name), "`{name}` is missing from: {line}");
    }
    assert!(
        line.contains(
            "emuterra-dark | emuterra-light | solarized | dracula | one-dark | emuterra-classic"
        ),
        "the allowed values are not printed as the dump's own list:\n  {line}"
    );
}

#[test]
fn config_set_then_get_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    let p = p.to_str().unwrap();

    let o = run(&["config", "set", "transfer.max_files", "16", "--config", p]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let o = run(&["config", "get", "transfer.max_files", "--config", p]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert_eq!(stdout(&o).trim(), "16");
}

/// A key a running window applies only after a restart says so on `config set`;
/// a live key prints no such note. The text and the schema dump share one source.
#[test]
fn config_set_says_when_a_key_applies_only_after_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    let p = p.to_str().unwrap();

    let o = run(&["config", "set", "ui.renderer", "cpu", "--config", p]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(
        stderr(&o).contains("Applies after restart."),
        "{}",
        stderr(&o)
    );

    let o = run(&[
        "config",
        "set",
        "terminal.scrollback_lines",
        "5000",
        "--config",
        p,
    ]);
    assert!(
        stderr(&o).contains("Applies to new sessions"),
        "{}",
        stderr(&o)
    );

    let o = run(&[
        "config",
        "set",
        "terminal.line_height",
        "1.3",
        "--config",
        p,
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(!stderr(&o).contains("Applies"), "{}", stderr(&o));

    let o = run(&["config", "dump-schema"]);
    let line = stdout(&o)
        .lines()
        .find(|l| l.starts_with("ui.renderer |"))
        .unwrap_or_default()
        .to_string();
    assert!(line.ends_with("Applies after restart."), "{line}");
}

#[test]
fn config_set_of_an_out_of_range_value_is_refused_with_exit_8() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");

    // Out of range and not finite are refused like `abc` is.
    for v in ["9999", "1e400", "nan"] {
        let o = run(&[
            "config",
            "set",
            "terminal.font_size",
            v,
            "--config",
            p.to_str().unwrap(),
        ]);
        assert_eq!(code(&o), 8, "{v}: {}", stderr(&o));
        assert!(
            stderr(&o).contains("out of range (allowed:"),
            "the message names the range: {}",
            stderr(&o)
        );
        assert!(
            stdout(&o).is_empty(),
            "no `key = value` line: {}",
            stdout(&o)
        );
    }
    assert!(!p.exists(), "nothing was written");
}

#[test]
fn config_set_of_unknown_key_exits_8() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    let o = run(&[
        "config",
        "set",
        "transfer.no_such_key",
        "1",
        "--config",
        p.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 8, "an unknown key = 8: {}", stderr(&o));
    assert!(
        stderr(&o).contains("config list"),
        "the message says how to find the keys"
    );
}

/// `config set` holds an exclusive lock around the whole read-modify-write
/// (`Settings::update`), so after success there must be **neither** a lock nor a
/// temporary file in the config directory.
///
/// The claim is deliberately about the **artefacts this command creates**, and
/// not about the whole content of the directory: `keyring_index.toml`
/// (`emuterra-secrets`) legitimately lives next to `settings.toml`, and the claim
/// "the directory contains exactly one file" would fail because of a file this
/// command did not even create. All that is missing is that `settings.toml`
/// appears — without it the write did not succeed either.
#[test]
fn config_set_leaves_no_lock_and_no_temporary_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    let o = run(&[
        "config",
        "set",
        "transfer.max_files",
        "16",
        "--config",
        p.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let names = names_in_dir(d.path());
    assert!(names.contains(&"settings.toml".to_string()), "{names:?}");
    assert_eq!(
        without_locks_and_temporaries(&names),
        Vec::<String>::new(),
        "after `config set` there is neither a lock nor a temporary file: {names:?}"
    );
}

/// `config set` into a directory that does not exist yet has to create it: the
/// first `config set` on a fresh installation writes into `~/.config/emuterra/`,
/// and that directory does not exist yet. The lock (`<file>.lock`) is created
/// before the temporary file, so the directory has to exist before it.
#[test]
fn config_set_creates_a_missing_directory() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("emuterra").join("settings.toml");
    let o = run(&[
        "config",
        "set",
        "transfer.max_files",
        "16",
        "--config",
        p.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));

    let o = run(&[
        "config",
        "get",
        "transfer.max_files",
        "--config",
        p.to_str().unwrap(),
    ]);
    assert_eq!(stdout(&o).trim(), "16");

    let names = names_in_dir(p.parent().unwrap());
    assert!(names.contains(&"settings.toml".to_string()), "{names:?}");
    assert_eq!(
        without_locks_and_temporaries(&names),
        Vec::<String>::new(),
        "creating the directory leaves nothing else: {names:?}"
    );
}

/// `config get` and `config list` **must not** silently return default values
/// when `settings.toml` exists but cannot be read.
///
/// `ConfigError::Unreadable` exists precisely for that: default values in that
/// case mean "I cannot see what you set, I assume it is nothing", and the next
/// `config set` would replace that file (`rename` asks for write permission on the
/// **directory**, not on the file). The doc comment of that variant says so
/// explicitly, and `cmd_config::load` was throwing the fault away with
/// `unwrap_or_default` — so the message that exists never reached the user.
///
/// A path that exists but is not readable as a file (`EISDIR`) is the same
/// deterministic stand-in for the user's case that
/// `config_set_does_not_overwrite_a_file_that_is_not_readable` already uses for
/// `set`.
#[test]
fn config_get_and_list_refuse_an_unreadable_file() {
    for command in [
        vec!["config", "get", "transfer.max_files"],
        vec!["config", "list"],
    ] {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("settings.toml");
        std::fs::create_dir(&p).unwrap();

        let mut args = command.clone();
        args.extend(["--config", p.to_str().unwrap()]);
        let o = run(&args);
        let msg = stderr(&o);
        assert_eq!(code(&o), 8, "{command:?} on an unreadable file = 8: {msg}");
        assert!(
            msg.contains("cannot read") && names(&msg, &p),
            "{command:?}: the message has to name the file that cannot be read: {msg}"
        );
        assert!(
            !stdout(&o).contains("transfer.max_files"),
            "{command:?}: default values must not be shown as if the file \
             existed: {}",
            stdout(&o)
        );
    }
}

/// `config list` without `settings.toml` is **not** a fault: the file is not there
/// yet, so the default values are printed. This is the opposite of the previous
/// test and the boundary between `NotFound` and `Unreadable` from `ConfigError`.
#[test]
fn config_list_without_the_file_is_the_default() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    let o = run(&["config", "list", "--config", p.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(
        stdout(&o).contains("transfer.max_files"),
        "the default values are printed when there is no file: {}",
        stdout(&o)
    );
}

/// The message about a **taken lock** names `settings.toml`, not
/// `settings.toml.lock`.
///
/// The lock is created here, with "foreign" ownership: the file exists, so
/// `config set` exits with 8. Stopping a real `emuterra` command is not needed and
/// would not be deterministic.
///
/// The **`lock_stale_ms`** in the test's own settings is what keeps the lock
/// **taken**: the lock file is only *fresh* at the moment it is written, and
/// the command that has to find it takes **seconds** to start on a machine
/// whose antivirus scans every new binary (measured: `emt --version`
/// alone took 7–14 s, and 30 s under a release build beside it). A lock that
/// goes stale while the command is still starting is **taken over** — which
/// is the product's own rule for a lock whose owner died — and the command
/// would then succeed, and the test would report a fact about the machine
/// instead of about the message. The threshold here is an hour: the lock of
/// this test cannot go stale while the test runs.
#[test]
fn the_message_about_a_taken_lock_names_the_real_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    std::fs::write(
        &p,
        "[general]\nlock_wait_ms = 100\nlock_stale_ms = 3600000\n",
    )
    .unwrap();
    std::fs::write(d.path().join("settings.toml.lock"), "").unwrap();

    let o = run(&[
        "config",
        "set",
        "transfer.max_files",
        "16",
        "--config",
        p.to_str().unwrap(),
    ]);
    let msg = stderr(&o);
    assert_eq!(code(&o), 8, "a taken lock = 8: {msg}");
    assert!(
        msg.contains("cannot lock") && names(&msg, &p),
        "the message has to name the file that is being written: {msg}"
    );
    // The lock file name is left out of the message: the user does not know it and
    // cannot look for it; the action that is offered is `general.lock_wait_ms`, not
    // a file. (The only allowed occurrence of `.lock` in the message is that schema
    // key.)
    let without_path = msg.replace(p.to_str().unwrap(), "<FILE>");
    assert!(
        !without_path.contains("settings.toml.lock") && !without_path.contains(".lock/"),
        "the message must not name the lock file — the user does not know it exists: {msg}"
    );
    assert!(
        msg.contains("general.lock_wait_ms"),
        "the message has to offer an action: {msg}"
    );
}

/// The message about a file that **cannot be read** does not rewrite the file and
/// says what to do.
///
/// A path that exists but is not readable as a file (`EISDIR`) is the
/// deterministic stand-in for the user's case: root's `settings.toml` with `0600`
/// in one user's directory. The old logic mapped the `read_to_string` branch to
/// the default values, so `config set` quietly replaced the file — `rename` asks
/// for permission on the directory, not on the file.
#[test]
fn config_set_does_not_overwrite_a_file_that_is_not_readable() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");
    std::fs::create_dir(&p).unwrap();

    let o = run(&[
        "config",
        "set",
        "transfer.max_files",
        "16",
        "--config",
        p.to_str().unwrap(),
    ]);
    let msg = stderr(&o);
    assert_eq!(code(&o), 8, "an unreadable file = 8: {msg}");
    assert!(
        msg.contains("cannot read") && names(&msg, &p),
        "the message has to name the file that cannot be read: {msg}"
    );
    assert!(
        p.is_dir(),
        "the file that cannot be read is NOT replaced: the user would lose every \
         setting without a message"
    );
    let names = names_in_dir(d.path());
    assert_eq!(
        without_locks_and_temporaries(&names),
        Vec::<String>::new(),
        "the fault happens before taking the lock: there is neither a `.lock` nor a \
         `.tmp`: {names:?}"
    );
}

/// A fault on the way to the disk leaves no stale files, and the message does not
/// name files the user does not know.
///
/// **Why the old test was deleted and not fixed.** It claimed in its doc comment
/// that the failure is caused by `rename` on a directory — the target was the
/// directory. Since the `Unreadable` change it is the **read**, not the write:
/// `update` reports `EISDIR` before taking the lock, so `rename` is never reached
/// at all. The claim in that doc was therefore false, and the executed part was a
/// weaker duplicate of `config_set_does_not_overwrite_a_file_that_is_not_readable`
/// (same target, same exit, same claim about directory cleanliness, with a
/// stronger message). The test is gone; this paragraph is what it claimed.
///
/// **What this test claims that the old one did not claim executably.** (1) An
/// unknown key — a fault the CLI can cause that goes through neither
/// `create_dir_all` nor taking the lock — creates **nothing** in the config
/// directory, including `settings.toml` itself. (2) The message names neither
/// `.lock` nor `.tmp`: the user does not know those files exist, so their name
/// does not help.
///
/// **What this test cannot prove, and why.** A failure of the **write** after
/// taking the lock needs an obstacle on the path of the temporary file, and that
/// name carries the PID of the `emuterra` process — not the PID of the test, and
/// the test does not know it in advance. That path is therefore not reachable from
/// a CLI test. It is covered at another level:
/// `the_lock_is_released_if_the_write_fails`
/// (`crates/emuterra-session/tests/concurrent.rs`) creates a directory at
/// `settings.toml.<pid>.tmp` of **its own** process and thereby provokes a write
/// failure after taking the lock. This test is not a replacement for that, but a
/// claim about what the CLI test alone can provoke.
#[test]
fn a_failed_config_set_on_another_fault_leaves_no_stale_files() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("settings.toml");

    // An unknown key: a fault **before** any contact with the disk.
    let o = run(&[
        "config",
        "set",
        "transfer.has_this",
        "1",
        "--config",
        p.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 8, "an unknown key = 8: {}", stderr(&o));
    let mut names = names_in_dir(d.path());
    names.sort();
    assert!(
        names.is_empty(),
        "the config directory must not get a file or a lock because of a write \
         fault: {names:?}"
    );
    assert!(
        !stderr(&o).contains(".lock") && !stderr(&o).contains(".tmp"),
        "the message must not name files the user does not know: {}",
        stderr(&o)
    );
}

#[test]
fn config_list_shows_every_key_sorted() {
    let o = run(&["config", "list", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    let arr = v.as_array().expect("an array");
    assert!(arr.len() > 50);
    let keys: Vec<&str> = arr.iter().map(|x| x["key"].as_str().unwrap()).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted, "the output has to be sorted");
}

#[test]
fn no_color_when_stdout_is_not_a_tty() {
    let o = run(&["--help"]);
    let out = stdout(&o);
    assert!(!out.contains('\u{1b}'), "no ANSI codes in the pipe");
}

#[test]
fn help_mentions_the_real_commands() {
    let o = run(&["--help"]);
    let out = stdout(&o);
    // `bookmark` was added; without this item the test would still pass on code
    // without the `bookmark` command, because the list does not claim to be
    // complete — and the main `--help` is a contract.
    for cmd in ["hosts", "show", "validate", "config", "bookmark", "version"] {
        assert!(out.contains(cmd), "help does not mention `{cmd}`:\n{out}");
    }
}

/// **`--help` and `--version` must exit 0, not 2.**
///
/// clap reports help and version through the **same** `Err` channel as a usage
/// fault (`ErrorKind::DisplayHelp` / `DisplayVersion`), so `Cli::try_parse()`
/// returns `Err` for `emt --help` exactly as it does for a bad flag. The
/// old `main` mapped *every* `Err` to `EXIT_USAGE` (2), which means the help and
/// the version printed correctly and then the process claimed a usage fault.
///
/// That is not a cosmetic difference. A script that does
/// `emt --version >/dev/null || echo broken` prints "broken" for a working binary, and
/// `ci/measure.py` measures the startup time by running `--version` — so this
/// defect stopped that measurement from completing at all.
///
/// The two tests above (`no_color_when_stdout_is_not_a_tty`,
/// `help_mentions_the_real_commands`) assert **stdout only** and were green the
/// whole time — the standard shape of a test that passes for the wrong reason.
/// This one asserts what a script and `measure.py` actually read.
#[test]
fn help_and_version_exit_zero_and_not_a_usage_fault() {
    for args in [vec!["--help"], vec!["--version"]] {
        let o = run(&args);
        assert_eq!(
            code(&o),
            0,
            "`emt {}` has to exit 0 — clap delivers help and version as an `Err`, \
             and treating that as a usage fault is what made it exit 2. stdout: {}",
            args[0],
            stdout(&o)
        );
    }
}

/// The counterpart: a **real** usage fault still exits 2. Without this the fix
/// above could be made by returning 0 for every `Err`, which would break the
/// exit-code contract a script relies on.
#[test]
fn a_real_usage_fault_still_exits_two() {
    let o = run(&["--no-such-flag"]);
    assert_eq!(
        code(&o),
        2,
        "an unknown flag is a usage fault and must stay 2: {}",
        stderr(&o)
    );
}

/// **The version reads nothing.**
///
/// `emt --version` is the fastest way to ask what a program is, and it is
/// the way a script and a person both use. It must not read the settings
/// file, must not parse the catalogue, must not touch the credential store
/// and must not look for the window's socket: the version line is a fact
/// about the **build**, and the build is what the binary carries.
///
/// The proof is a **settings file that cannot be read** — a directory where
/// the file should be. The second half of the test is what makes the first
/// half mean something: the same file **is** a fault for a command that reads
/// the settings (exit 8, the settings' own code), so the version's silence
/// about it is the version's own doing and not the file's harmlessness.
#[test]
fn the_version_reads_no_settings_and_no_catalogue() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let broken = dir.path().join("settings.toml");
    // A **directory** where the settings file should be: it cannot be read,
    // and every command that reads the settings says so.
    std::fs::create_dir(&broken).expect("the directory that stands in for the file");
    let broken = broken.to_str().expect("a path");

    let o = cli()
        .args(["--config", broken, "--version"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    assert_eq!(
        code(&o),
        0,
        "the version must not stop for a settings file it never reads: {}",
        stderr(&o)
    );
    assert!(
        stdout(&o).starts_with("emt "),
        "the version is printed: {}",
        stdout(&o)
    );
    assert!(
        stderr(&o).is_empty(),
        "the version says nothing on stderr — it read nothing and it faulted \
         about nothing: {}",
        stderr(&o)
    );

    // The same file stops a command that **does** read the settings.
    let o = cli()
        .args(["--config", broken, "config", "list"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    assert_eq!(
        code(&o),
        8,
        "a settings file that cannot be read is the settings' own fault (exit \
         8) — and the version above did not have it, because it did not read \
         the file: {}",
        stderr(&o)
    );
}

#[test]
fn ssh_config_is_read_only_never_written() {
    // The CLI only reads the config here; the test guards that the file
    // does not change
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let before = std::fs::read_to_string(&cfg).unwrap();
    run(&["hosts", "--ssh-config", cfg.to_str().unwrap()]);
    run(&["show", "web", "--ssh-config", cfg.to_str().unwrap()]);
    run(&["validate", cfg.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), before);
    assert!(Path::new(&cfg).exists());
}

/// `validate` **silently ignored** `--ssh-config` and always looked at the default
/// path. On Linux that is invisible — the default path usually exists — while on
/// Windows, where the default path does not exist, the message claimed the file
/// does not exist and pointed at the wrong place.
///
/// The proof from a real Windows run (before the fix):
/// ```text
/// PS> emt validate --ssh-config C:\temp\lt-verify\ssh_config
/// ✗ .\.ssh\config does not exist
/// ```
#[test]
fn validate_honours_the_ssh_config_flag() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    // `HOME` to an empty directory: the default path **does not exist**, so the
    // test fails if the flag is ignored. Without this the test would pass on this
    // machine and on the old code too, because the default path happens to exist —
    // a test that passes for the wrong reason.
    let empty_home = tempfile::tempdir().unwrap();
    let o = cli()
        .args(["validate", "--ssh-config", cfg.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .env("HOME", empty_home.path())
        .env("USERPROFILE", empty_home.path())
        .output()
        .expect("emuterra starts");
    let err = stderr(&o);
    assert_eq!(code(&o), 0, "a valid file has to pass: {err}");
    assert!(
        !err.contains("does not exist"),
        "the flag was ignored — the command looked at the default path: {err}"
    );
}

/// The advice in the message has to point at the flag that really controls **this**
/// file. `--config` is the path to `settings.toml`, so the old advice pointed at
/// a file that is not even connected to the fault.
#[test]
fn the_advice_for_a_missing_ssh_config_points_at_the_right_flag() {
    let d = tempfile::tempdir().unwrap();
    let missing = d.path().join("does-not-exist");
    let o = run(&["validate", "--ssh-config", missing.to_str().unwrap()]);
    assert_eq!(code(&o), 8);
    let err = stderr(&o);
    assert!(
        err.contains("--ssh-config"),
        "the advice has to name `--ssh-config`: {err}"
    );
    assert!(
        !err.contains("point --config "),
        "the advice points at `--config`, and that is the path to `settings.toml`: {err}"
    );
    assert!(
        names(&err, &missing),
        "the message has to name the file that is being looked for: {err}"
    );
}

/// Two explicit sources that differ are a **contradiction**, not a priority. A
/// silent choice of one means the user of one path looks at the other.
#[test]
fn two_different_ssh_config_arguments_are_a_contradiction_not_a_silent_choice() {
    let d = tempfile::tempdir().unwrap();
    let a = fixture_config(&d);
    let b = d.path().join("second-config");
    std::fs::write(&b, "Host web\n    HostName 10.9.9.9\n").unwrap();
    let o = run_isolated(&[
        "validate",
        a.to_str().unwrap(),
        "--ssh-config",
        b.to_str().unwrap(),
    ]);
    assert_eq!(
        code(&o),
        8,
        "contradictory sources have to fail: {}",
        stderr(&o)
    );
    let err = stderr(&o);
    assert!(
        err.contains("--ssh-config"),
        "the message has to name the flag: {err}"
    );
    assert!(
        err.contains("pass only one"),
        "the message has to say what to do: {err}"
    );
    assert!(
        !err.contains("does not exist"),
        "neither of the two existing files should be reported as missing: {err}"
    );
}

/// **A guard, not a reproduction.** The first two tests fail on the old code;
/// this one does not, because the old code at this entry point already gives the
/// correct result. Its purpose is the opposite: that the fix does not turn a
/// silent choice into a **strict refusal** of a legitimate way of naming the same
/// path twice.
#[test]
fn the_same_file_given_two_ways_is_not_a_contradiction() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let o = run(&[
        "validate",
        cfg.to_str().unwrap(),
        "--ssh-config",
        cfg.to_str().unwrap(),
    ]);
    assert_eq!(
        code(&o),
        0,
        "the same input given twice is not a fault: {}",
        stderr(&o)
    );
    assert!(
        !stderr(&o).contains("pass only one"),
        "identical paths must not be reported as a contradiction"
    );
}

/// The design, asserted in the way each platform can actually satisfy it.
///
/// ## Why the two halves differ
///
/// The rule is "a path under the home is shortened to `~/…`", and the test puts
/// the file inside a **fake** home so that `~` can arise. On Unix that works
/// because the home comes from the `HOME` variable this test sets. On Windows it
/// does not, because nothing sets that home:
///
/// ```text
/// dirs-7.0.0/src/win.rs
///   pub fn home_dir() -> Option<PathBuf> { dirs_sys::known_folder_profile() }
/// dirs-sys-0.5.0/src/lib.rs  ->  Shell::FOLDERID_Profile
/// ```
///
/// `home_dir()` asks `SHGetKnownFolderPath`. **`HOME` and `USERPROFILE` are both
/// read by nothing**, so the file really is outside the user's profile, the full
/// path really is the correct message, and asserting `~` there is asserting a
/// falsehood. Run 39184567010 said so with a backtrace:
///
/// ```text
/// ---- messages_about_the_ssh_config_show_a_tilde_instead_of_the_full_path ----
/// panicked at .\tests\cli.rs:873
/// ```
///
/// Neither platform asserts nothing.
///
/// The rule itself — `display_path` really does turn `C:\Users\…\Documents\x`
/// into `~/Documents/x` — is tested on **both** platforms by
/// `emuterra-fsutil`'s `display_path`, whose `home()` is `cfg!(windows)` inside one
/// test body, so it does run on a Windows machine. The same reasoning is written
/// out in `bookmark.rs`, which hit this first.
#[cfg(unix)]
fn assert_the_path_is_shown_as_the_rules_say(text: &str, full: &Path, what: &str) {
    assert!(text.contains("~/"), "{what} has to use `~`: {text}");
    assert!(
        !text.contains(&full.display().to_string()),
        "{what} still prints the full path: {text}"
    );
}

#[cfg(windows)]
fn assert_the_path_is_shown_as_the_rules_say(text: &str, full: &Path, what: &str) {
    //     the `validate` fault must still carry the path it was given: ✗
    //     ~/AppData/Local/Temp/.tmp3L1O18/does-not-exist/file does not exist
    //
    // The fake home stops the *test* creating the situation on purpose, but the
    // temporary directory really **is** under the user's profile, so the rule fires
    // and the message is shortened. What the rule never removes is the file's own
    // name, so that is what is checked here — a message that said only `~/…` would
    // identify nothing.
    assert!(
        !text.contains(&full.display().to_string()),
        "{what} still prints the full path: {text}"
    );
    let name = full
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        text.contains(&name),
        "{what} must still name the file (`{name}`), shortened or not: {text}"
    );
}

/// `the design` asks for `~` instead of the full path. These two messages were
/// **bypassing** the rule: they used `path.display()` while the settings and
/// `write_atomic` faults already showed `~/…`. One fault, two shapes.
///
/// `HOME` is set here to a directory in which the file really lives, so that the
/// test can claim that `~` **arises** — with the file in `/tmp` the default path
/// is not under the home and the test would pass without the rule.
#[test]
fn messages_about_the_ssh_config_show_a_tilde_instead_of_the_full_path() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture_config(&d);
    let home = cfg.parent().unwrap().parent().unwrap().to_path_buf();

    // The path has to be **under the home** — otherwise the full path is exactly
    // the behaviour and the test would claim the wrong thing. An earlier version
    // used `/does-not-exist/file`, which is not under the home, and failed
    // because of that.
    let missing = home.join("does-not-exist").join("file");
    let empty = cli()
        .args(["validate", "--ssh-config", missing.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .output()
        .expect("emuterra starts");
    let err = stderr(&empty);
    assert_the_path_is_shown_as_the_rules_say(&err, &missing, "the `validate` fault");

    // An empty config in `~/.ssh` gives an empty list — and that message carries
    // the path too.
    let empty_cfg = home.join(".ssh").join("config");
    std::fs::create_dir_all(empty_cfg.parent().unwrap()).unwrap();
    std::fs::write(&empty_cfg, "Host *\n    User u\n").unwrap();
    let out = cli()
        .args(["hosts", "--ssh-config", empty_cfg.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .output()
        .expect("emuterra starts");
    let err = stderr(&out);
    assert_the_path_is_shown_as_the_rules_say(&err, &empty_cfg, "the `hosts` fault");

    // The headers go to **stdout**. The previous version of this test wrote
    // `Host *`, so the list was empty and the branch that prints the path in the
    // header was never even started — the mutation that returns it to the full
    // path passed unnoticed. Here the list has to be non-empty.
    // The content is **written**, not copied: `fixture_config` already lives at
    // `<home>/.ssh/config`, so the source and the destination land on the same
    // path and the copying silently misses (twice in a row, until I looked at the
    // output).
    let full_ssh = home.join(".ssh");
    std::fs::create_dir_all(&full_ssh).unwrap();
    std::fs::write(
        full_ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n    Port 2222\n\nHost db\n    HostName 10.0.0.2\n",
    )
    .unwrap();
    let cfg_full = full_ssh.join("config");
    let cfg_str = cfg_full.to_str().unwrap().to_string();

    let hosts = cli()
        .args(["hosts", "--ssh-config", &cfg_str])
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .output()
        .expect("emuterra starts");
    let out1 = stdout(&hosts);
    assert!(
        out1.contains("host"),
        "the list has to be non-empty for the header to carry a path at all: {out1}"
    );
    assert_the_path_is_shown_as_the_rules_say(&out1, &cfg_full, "the `hosts` header");

    // `validate` in the **human** form: both branches (no problems / there are
    // problems).
    // One shape: `validate` in the human form. A loop with one element was written
    // as if the whole array starts — clippy sees that too.
    let r = cli()
        .args(["validate", "--ssh-config", cfg_str.as_str()])
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .output()
        .expect("emuterra starts");
    let txt = format!("{}{}", stdout(&r), stderr(&r));
    assert_the_path_is_shown_as_the_rules_say(&txt, &cfg_full, "`validate`");

    // **JSON deliberately does NOT use `~`.**
    //
    // Expecting `~` here would be wrong: a test that
    // claimed that JSON also has to have `~`, and it failed — while the behaviour
    // was correct.
    let r = cli()
        .arg("validate")
        .arg("--json")
        .arg("--ssh-config")
        .arg(&cfg_str)
        .env("NO_COLOR", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .output()
        .expect("emuterra starts");
    let j = stdout(&r);
    assert!(
        json_carries(&j, &cfg_full),
        "JSON has to carry the real path a script can open: {j}"
    );
    assert!(
        !j.contains("~"),
        "JSON must not shorten the path to `~`: {j}"
    );
}

/// `validate --json` is for diagnostics whose origin is not known, and it
/// **invented** `"file":"Match"` and `"line":0` — the **contract** fields for
/// scripts claimed the file was named "Match" and that the line was number 0. A
/// script that opens the file and jumps to the line got a pointer to the wrong
/// place.
///
/// For a diagnostic that **does** know the origin (`Match exec` really is an
/// unsupported condition) the output has to carry the real file and the real line,
/// and `line` has to be `null` — never `0` — when the place really does not exist.
#[test]
fn json_diagnostics_carry_the_real_file_and_line_instead_of_invented_ones() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("s.conf");
    std::fs::write(
        &cfg,
        "Host web\n    HostName 10.0.0.1\n\nMatch exec \"true\"\n    User u\n",
    )
    .unwrap();
    let o = run(&["validate", "--json", "--ssh-config", cfg.to_str().unwrap()]);
    assert_eq!(
        code(&o),
        8,
        "an unsupported condition has to fail: {}",
        stderr(&o)
    );
    let j = stdout(&o);

    assert!(
        !j.contains("\"file\":\"Match\""),
        "the `Match` file name is invented: {j}"
    );
    assert!(
        !j.contains("\"line\":0"),
        "`0` was a reserved value for `unknown`, not a line number: {j}"
    );
    assert!(
        json_carries(&j, &cfg),
        "the output has to carry the real file: {j}"
    );
    // `Match exec` is on line 4 (1-based). The space after `:` is in the pretty
    // output of `serde_json` — the claim has to cover both forms of the output,
    // because `validate --json` is not the only source of the same JSON.
    assert!(
        j.contains("\"line\": 4"),
        "the output has to carry the real line of the `Match` directive: {j}"
    );

    // A supported condition must not produce a diagnostic at all — there was a
    // false claim that the section is inert while `show` from the same section
    // read a value.
    let ok = d.path().join("ok.conf");
    std::fs::write(
        &ok,
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.1\n    Compression yes\n",
    )
    .unwrap();
    let o2 = run(&["validate", "--ssh-config", ok.to_str().unwrap()]);
    assert_eq!(
        code(&o2),
        0,
        "a supported condition must not give a diagnostic: {}",
        stderr(&o2)
    );
    assert!(
        !stdout(&o2).contains("unsupported-match"),
        "a supported condition is reported as unsupported: {}",
        stdout(&o2)
    );
}

/// A password on the **command line** is refused, and it is not even echoed.
///
/// ## Why this is a **binary** test
///
/// Because the refusal is the **parser's** shape: `password set` takes an
/// alias and a flag, and there is no argument a password could be given to.
/// A test of the library could not see that, because the library is handed an
/// already-parsed action — and the moment the parser grew a `password`
/// argument, every library test would still be green.
///
/// The second half is the redaction: `main.rs`'s
/// `redaction_of_unknown_argument` keeps the **value** out of the message,
/// because a message that repeats the password puts it in the terminal's
/// scrollback, in a CI log and in a screen capture.
#[test]
fn a_password_on_the_command_line_is_refused_and_not_echoed() {
    let dir = tempfile::tempdir().unwrap();
    let config = fixture_config(&dir);
    let out = run(&[
        "--ssh-config",
        config.to_str().unwrap(),
        "password",
        "set",
        "web",
        "hunter2",
    ]);
    assert_eq!(
        code(&out),
        2,
        "a password on the command line is a usage fault: {}{}",
        stdout(&out),
        stderr(&out)
    );
    let text = format!("{}{}", stdout(&out), stderr(&out));
    assert!(
        !text.contains("hunter2"),
        "the password must not be echoed: {text}"
    );
}

/// **Every built GUI action of the window has a CLI command**.
///
/// ## Why the GUI side is read from the **source**
///
/// Because the CLI may not depend on the window, and because a **table read by
/// hand** is a table that rots: a button added to the window would not be in
/// it, and the test would pass for the wrong reason. So the GUI side is read
/// out of the window's own files — the menu bar's table and the panels' buttons
/// — and every row found there has to be in the table below.
///
/// ## What "built" means
///
/// A menu row whose action is `ChromeAction::NotBuilt` is **not** built: the
/// window draws it disabled and says which phase builds it. A row that is not
/// built is not a parity claim, and the test says so explicitly — the three
/// rows of `Tools` and `Macros` are named, and the test fails if one of them
/// ever becomes a claim without a command.
///
/// ## What a purely visual action is
///
/// A button that only changes what the **window** shows — the sidebar, the
/// scrollback, a panel's own `Close` — has no CLI command, and the table
/// says **why**. The claim is not "the CLI does nothing here" but "this
/// action is the window's own", and it is written down so that a reader can
/// tell the two apart from a gap.
///
/// ## One absence that is a decision
///
/// The **window's geometry** has **no row**. It is the window's own state and
/// not a control — there is no button or menu row to list — and the CLI has no
/// window, so a row for it would be a row for a thing the CLI cannot do.
///
/// The window's files the table is read from, and the **kind** of row each
/// one holds.
const GUI_FILES: &[&str] = &[
    "status_details.rs",
    "menu_bar.rs",
    "host_details_dialog.rs",
    "session_sheet.rs",
    "hosts_page.rs",
    "import_dialog.rs",
    "export_dialog.rs",
    "preset_dialog.rs",
    "folder_key_dialog.rs",
    "key_batch_dialog.rs",
    "connect_dialog.rs",
    "vault_dialog.rs",
    "paste_dialog.rs",
    "conflict_dialog.rs",
    "transfer_confirm.rs",
    "osc52.rs",
    "tree_menu.rs",
    "ai_panel.rs",
    "ai_palette.rs",
    // The rest of the window. The table was **stale**: it read twelve files
    // and the window has more panels than that, and a button in a panel the
    // table does not read is a button the CLI may answer with nothing.
    "agent_forward_dialog.rs",
    // The macro **step editor** — a list of a macro's steps.
    "macro_steps.rs",
    // The **Commands page** — the pane's command history. The page draws **no
    // button**: its rows are the commands themselves, and its own words are
    // the catalogue's keys (the list the reader below takes).
    "commands_page.rs",
    "file_ops_dialog.rs",
    "host_key_dialog.rs",
    "kbdint_dialog.rs",
    "keybindings_page.rs",
    "keygen_dialog.rs",
    "typed_ssh_offer.rs",
    "parallel_dialog.rs",
    // The **host picker** — the checklist of every saved host, grouped by
    // folder, that the *Run on many hosts* form's **Hosts** field opens.
    "host_picker.rs",
    "passphrase_dialog.rs",
    "password_dialog.rs",
    "rotate_dialog.rs",
    "remote_keys_dialog.rs",
    "crash_panel.rs",
    "secret_dialog.rs",
    "sudo_dialog.rs",
    "settings_page.rs",
    "shell_integration_dialog.rs",
    "sync_dialog.rs",
    "syntax_editor.rs",
    "onboarding.rs",
    "context_menu.rs",
    "chrome.rs",
    // The **file picker**: the operating system's own dialog, and the two
    // questions it asks. The window draws no button for it — it is the
    // **OS's** window — so the table reads the picker's own list of
    // questions.
    "file_dialog.rs",
    // The panels the window draws **itself** — the ones that are not a
    // `*_dialog.rs` of their own: the updater's panel, the diff view, the
    // drop-upload panel, the tunnel's form and the panels of `app.rs` (the
    // copy's confirmation, the editor's question and the file that changed on
    // the server).
    "update_panel.rs",
    "diff_view.rs",
    "drop_upload.rs",
    "tunnel_form.rs",
    // The MCP activity panel: the last 200 tool calls of this window.
    "mcp_activity.rs",
    // The MCP confirmation panel: the person's *Allow* / *Refuse* for a
    // `send_input`.
    "ai_confirm.rs",
    "app.rs",
    // The **rebindable table** — the window's own list of what a key can do.
    // It lives in `emuterra-session`, and the CLI depends on that crate, so
    // the table is read from the **crate** and not from a copy of its text.
    "keybinds.rs",
];

/// What the CLI is expected to do about one GUI action.
enum Parity {
    /// The CLI command that does the same thing.
    Command {
        /// The words **after** `emuterra`.
        command: &'static [&'static str],
        /// A word the command's own `--help` has to carry.
        ///
        /// Empty when the command is the whole answer. It is not decoration:
        /// `import` and `import --from` are the same command, and the row
        /// that says "from another program" is only true if the flag is there.
        mentions: &'static str,
        /// What the command does **besides** the button — and what it leaves
        /// out.
        note: &'static str,
    },
    /// The action needs no command, and this is why.
    Visual(&'static str),
}

/// One row of the table: a GUI action and the CLI's answer to it.
struct Entry {
    /// The window's file the action is written in.
    file: &'static str,
    /// The label the window draws.
    label: &'static str,
    /// What the CLI is expected to do about it.
    parity: Parity,
}

/// The table itself — **every** built GUI action.
const PARITY: &[Entry] = &[
    // TYPED-SSH: this popup is a hint from a live local pane; the CLI has no
    // pane to observe, and `bookmark add` remains the direct command-line path.
    Entry {
        file: "typed_ssh_offer.rs",
        label: "typed-ssh-offer.save",
        parity: Parity::Visual("the offer depends on a live local terminal; use `bookmark add` in the CLI"),
    },
    Entry {
        file: "typed_ssh_offer.rs",
        label: "typed-ssh-offer.not-now",
        parity: Parity::Visual("the offer is a GUI-only choice over a live terminal command"),
    },
    Entry {
        file: "typed_ssh_offer.rs",
        label: "typed-ssh-offer.never",
        parity: Parity::Visual("the per-host suppression choice is persisted by the GUI settings flow"),
    },
    // --- the menu bar ------------------------------------------------------ a
    // second window of the running program, with a shell of its own.
    Entry {
        file: "menu_bar.rs",
        label: "New window",
        parity: Parity::Command {
            command: &["open", "--new-window"],
            mentions: "--new-window",
            note: "asks the running window (over the IPC socket) for a new window with a fresh \
                   local shell; it names no host and opens no tab",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "New local shell",
        parity: Parity::Visual(
            "a local shell is the window's own: the CLI opens no session, so there is \
             nothing for it to put a shell in",
        ),
    },
    // Its row is at the end of this table: the CLI's counterpart — `emt
    // open --layout quad` — is built, and the IPC reaches the window's own
    // geometry.
    //
    // The updater's panel and the licences panel.
    Entry {
        file: "menu_bar.rs",
        label: "Check for updates…",
        parity: Parity::Command {
            command: &["update"],
            mentions: "check",
            note: "the window's row checks the update server and **asks** before it \
                   installs; the command line's `update check` asks the same server and \
                   `update install` stages what it offers — and both refuse to install \
                   while the binary carries the published test key",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Licenses",
        parity: Parity::Command {
            command: &["licenses"],
            mentions: "",
            note: "the window's row says where the third-party notices are and what is \
                   in them; `licenses` says the same two facts from the shell",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Files…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "",
            note: "the row opens the **Files tab** — two panes over one session's own \
                   connection. The CLI's half is `emt sftp HOST ls`, which lists \
                   the same remote directory without a window; the local pane and the \
                   queue are the window's own",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Manage hosts…",
        parity: Parity::Command {
            command: &["hosts"],
            mentions: "--all",
            note: "the manager lists the config's hosts and the bookmarks together; \
                   `hosts --all` shows the two lists apart, because the two rows carry \
                   different values",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Import from SSH config…",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--group",
            note: "the checklist lets a person pick the hosts one by one; `import` \
                   names them, and the group is its `--group`",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Import from another program…",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--from",
            note: "PuTTY, RDM, SecureCRT, a CSV and Emuterra's own export",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Session browser",
        parity: Parity::Visual("the filter filters the **sidebar**, and the CLI has no sidebar"),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Export sessions…",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--format",
            note: "the seven formats, and the passwords are off by default on both sides",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Generate key…",
        parity: Parity::Command {
            command: &["key", "generate"],
            mentions: "--stdin",
            note: "the key command writes the same pair the window dialog generates",
        },
    },
    // The sidebar's answer to a `bookmarks.toml` that cannot be read.
    Entry {
        file: "app.rs",
        label: "empty-states.action.restore-bookmarks",
        parity: Parity::Command {
            command: &["bookmark", "restore"],
            mentions: "--from",
            note: "puts the newest backup that parses back, keeps the damaged file as \
                   `<file>.broken-<time>` and rotates nothing — the sidebar button's own call",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Show sidebar",
        parity: Parity::Visual("the sidebar is the window's own"),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Clear scrollback",
        parity: Parity::Visual("the scrollback belongs to a session, and the CLI opens no session"),
    },
    Entry {
        file: "menu_bar.rs",
        label: "SSH config diagnostics…",
        parity: Parity::Command {
            command: &["validate"],
            mentions: "",
            note: "the same collection: the panel lists the problems of the ssh \
                   config and of the files it includes, and `validate` prints \
                   them — one of them, not two",
        },
    },
    // The **parallel dialog** — *Run on many hosts…*.
    //
    // The reason says so, and it says what the two are: the window's half
    // is the dialog (the hosts, the preview and the three views of the run)
    // and the command line's half is the same three views over the same
    // rows.
    Entry {
        file: "menu_bar.rs",
        label: "Run on many hosts…",
        parity: Parity::Command {
            command: &["run"],
            mentions: "--stream",
            note: "the same run: the dialog shows the hosts it will run on and \
                   the command each of them gets, and `emt run` runs the \
                   same command over the same hosts and prints the same three \
                   views. The window asks nothing while the run goes on",
        },
    },
    // The **tunnels panel** — *Port forwarding…*.
    //
    // The CLI's half is `emt tunnel ls|add|rm|start|status`, and it is
    // the **same** store the window writes: the window's *Add a tunnel…*
    // form writes `tunnels.toml` in the shape the command line writes.
    //
    // The **exemption** is named in the note: stopping a tunnel the
    // **window** owns is not a command, until the window serves the IPC.
    Entry {
        file: "menu_bar.rs",
        label: "Macro library…",
        parity: Parity::Command {
            command: &["macro"],
            mentions: "ls",
            note: "the same macros in the same store: the panel lists them, \
                   plays them and makes new ones, and `emt macro` lists, \
                   shows, plays, imports and exports the macros of \
                   `macro.directory`",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Tunnels…",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "ls",
            note: "the same tunnels in the same file: the panel lists them, \
                   starts and stops them and makes new ones, and `emt \
                   tunnel` lists, adds, removes and starts the tunnels of \
                   `tunnels.toml` and of the bookmarks. **Exemption:** stopping a \
                    tunnel the **window** owns is still not a command — the window's IPC \
                    speaks tabs and panes only",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Preferences…",
        parity: Parity::Command {
            command: &["config"],
            mentions: "set",
            note: "the same file and the same locked write the panel makes",
        },
    },
    // The **macro recorder** is built — the window's *Macros → Record a
    // macro…* row asks for a name and records what the terminal would have
    // received.
    //
    // The recording is **window-only by nature**: a macro is recorded from
    // the keyboard and the mouse of a **window**, and the command line has
    // neither. The command line's half of the feature is `emt macro …`,
    // which reads, writes and checks the **same files**.
    Entry {
        file: "menu_bar.rs",
        label: "Record macro…",
        parity: Parity::Visual(
            "recording is the window's own: a macro is recorded from the keyboard \
             and the mouse of a window, and the command line has neither. The \
             files are the same ones — `emt macro` lists, shows, checks, \
             imports and exports them, and `emt macro play` plays one in the \
             running window",
        ),
    },
    // The Macros menu shows *Stop recording* while a recording runs.
    // It ends the window's own recording, so it is window-only for the same
    // reason as *Record a macro…*.
    Entry {
        file: "menu_bar.rs",
        label: "Stop recording",
        parity: Parity::Visual(
            "recording is the window's own: a macro is recorded from the keyboard \
             and the mouse of a window, and the command line has neither, so there \
             is no recording for a command to stop. The files are the same ones — \
             `emt macro` lists, shows, checks, imports and exports them",
        ),
    },
    // The Settings menu carries the page's two **view** actions, because the
    // page has no click of its own for either. They
    // change how the page is **read** and not a value of the program: nothing is
    // written, no setting exists for either, and the shell has no page to read —
    // `emt config list` always prints the keys, so there is nothing for a
    // command to switch.
    Entry {
        file: "menu_bar.rs",
        label: "Show technical names",
        parity: Parity::Visual(
            "showing the raw keys is how the page is viewed; `emt config list` \
             always prints the keys, so there is nothing for a command to switch, \
             and nothing is written to `settings.toml`",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Copy key",
        parity: Parity::Visual(
            "the key is already in `emt config list`'s own output; copying is \
             the window's clipboard and the shell has none",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Command palette…",
        parity: Parity::Visual(
            "the palette is a search over what this window can do and show; in a \
             shell `emt --help` lists the commands",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Keybindings…",
        parity: Parity::Command {
            command: &["keybinds", "export"],
            mentions: "",
            note: "the row opens the **Keybindings panel** — the table of the \
                   rebindable actions, with the *Record* and *Reset* buttons. The \
                   CLI's half is `emt keybinds export` (the bindings in a \
                   file) and `emt keybinds import` (a file's bindings into \
                   the settings); the panel's **recording** of a key is the \
                   window's own, and the panel's writes are the same locked \
                   write `emt config set` makes",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Help",
        parity: Parity::Command {
            command: &[],
            mentions: "",
            note: "the command's own help",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "About Emuterra",
        parity: Parity::Command {
            command: &["version"],
            mentions: "",
            note: "the version, the schema version and the platform",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "&Getting started",
        parity: Parity::Visual("reopens the optional Home guide in the running window"),
    },
    // The **command list**. The row is **built**, so the table has to answer
    // for it — and the answer is that it needs no command, and why.
    Entry {
        file: "menu_bar.rs",
        label: "Commands…",
        parity: Parity::Visual(
            "the command stack belongs to a **live pane**, and the CLI has no pane",
        ),
    },
    // The **shell-integration panel** — *Shell integration…*. The row is
    // **built**, so the table has to answer for it — and the answer is the
    // command that does the same thing over the same functions in
    // `emuterra-session`.
    Entry {
        file: "menu_bar.rs",
        label: "Shell integration…",
        parity: Parity::Command {
            command: &["shell-integration"],
            mentions: "install",
            note: "the panel is the window's half of the command: the status of every \
                   shell, the snippet for a remote host and the diff of the change \
                   that would be made to the rc file. The command does the same \
                   thing over the same functions, and `install` writes the block \
                   into a local rc file — a remote host is never written to",
        },
    },
    // The *Files* tab. The row is **built**, so the table has to answer for it
    // — and the answer is the two transfer commands, which read the same
    // settings and use the same engine as the panes do.
    Entry {
        file: "menu_bar.rs",
        label: "Files…",
        parity: Parity::Command {
            command: &["put"],
            mentions: "--verify",
            note: "the tab is the window's two panes and its queue; `emt put` \
                   and `emt get` move a file over SFTP with the same \
                   verification, and `emt transfer ls|pause|resume|cancel` \
                   acts on the queue's journal. The **local** pane has no command: \
                   it is the window's own file list",
        },
    },
    // --- the host's panel ---------------------------------------------------
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.hide",
        parity: Parity::Visual("hiding the password again is a panel's own business"),
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.show",
        parity: Parity::Command {
            command: &["secret", "ls"],
            mentions: "",
            note: "the CLI shows the **keys** and never a value, so the \
                   command that lists what is saved is the CLI's half of this button",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "button-copy",
        parity: Parity::Command {
            command: &["secret", "ls"],
            mentions: "",
            note: "the same reason: a value is never printed, so there is nothing to \
                   copy — the password goes into the store with `secret set`",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.forget",
        parity: Parity::Command {
            command: &["secret", "rm"],
            mentions: "",
            note: "the value is taken out of the store",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.rotate-key",
        parity: Parity::Command {
            command: &["key", "rotate"],
            mentions: "",
            note: "the same five steps, and the same rule that no step can lock the \
                   person out",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.server-keys",
        parity: Parity::Command {
            command: &["key", "remote"],
            mentions: "",
            note: "the keys the server accepts for the host's account; `key remote list                    HOST` shows them and `add` and `remove` change them",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.install-key",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "",
            note: "the `ssh-copy-id` case: a host that uses a password",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "host-details-dialog.save-as-preset",
        parity: Parity::Command {
            command: &["bookmark", "preset", "save"],
            mentions: "",
            note: "the preset carries the session's settings and not the host's identity",
        },
    },
    Entry {
        file: "session_sheet.rs",
        label: "session-sheet.tags",
        parity: Parity::Command {
            command: &["bookmark", "tag"],
            mentions: "add",
            note: "the Basic host-details tag field uses `bookmark tag add|rm|ls` on the same bookmark",
        },
    },
    // The Advanced tab's **Startup macro** choice. `app/modals/session.rs`
    // builds the row out of the sheet's own `SessionField`, and the field's list
    // — `session_sheet.rs`, the file this row is named under — writes the
    // catalogue key.
    Entry {
        file: "session_sheet.rs",
        label: "session-sheet.startup-macro",
        parity: Parity::Command {
            command: &["bookmark", "edit"],
            mentions: "--startup-macro",
            note: "the sheet seals the named macro with `emuterra_core::macro_seal::seal` \
                   and writes the blob on the bookmark; `emt bookmark add|edit HOST \
                   --startup-macro NAME` seals through the **same** function and \
                   `--no-startup-macro` is the row's *None*. What the shell leaves out is \
                   the row's own list: it takes a name and does not read the machine's \
                   macro directory, and a blob the store cannot open stays unreadable to \
                   the window and the command line",
        },
    },
    // `app/modals/session.rs` draws each of them as a `ModalRow::Select` out of the
    // field this file writes, so both are dispositioned here — under the file that
    // writes their words, the way *Startup macro* above is.
    Entry {
        file: "session_sheet.rs",
        label: "connect-dialog.auth-mode",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "--password-save",
            note: "the row edits the bookmark's own `auth.mode`, and the command writes that \
                   field from `ssh.password_policy` — `emt bookmark add` puts the \
                   policy's name into the record's `[bookmark.auth] mode` and \
                   `--password-save` / `--no-password-save` is its `auth.remember`, while \
                   `bookmark ls --json` prints the pair back. What the shell leaves out is \
                   the row's own scope: `bookmark edit` names no auth flag, so a host's \
                   pinned mode is chosen from the settings' policy and not per bookmark",
        },
    },
    Entry {
        file: "session_sheet.rs",
        label: "session-sheet.host-key-checking",
        parity: Parity::Command {
            command: &["bookmark", "edit"],
            mentions: "--strict-host-key-checking",
            note: "the row writes the bookmark's own `strict_host_key_checking` \
                   and *From SSH config* removes it; `emt bookmark add|edit \
                   HOST --strict-host-key-checking yes|no|accept-new|ask|inherit` writes the \
                   same field through the same reader (`parse_strict_choice`), and `bookmark \
                   ls --json` prints it back",
        },
    },
    Entry {
        file: "session_sheet.rs",
        label: "session-sheet.sftp-mode",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "--scp",
            note: "the row pins `sftp.mode` for this host out of the schema's own three \
                   names, and the shell reads that pin: `emt sftp`, `put` and `get` \
                   take the bookmark's pin first and the `sftp.mode` setting after it — the \
                   one `sftp_pin` and `SftpMode::resolve` the window calls too — and \
                   `--scp` forces SCP whatever either says, while `config set sftp.mode \
                   NAME` writes the machine's default and refuses a fourth name with the \
                   three. What the shell leaves out is the write of the pin itself: no \
                   command names `sftp_mode`",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["secret", "set"],
            mentions: "",
            note: "the password form's own Save",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "button-unlock",
        parity: Parity::Command {
            command: &["vault", "status"],
            mentions: "",
            note: "the panel's Unlock asks for the master password; the command line asks on demand, and `vault status` does it alone",
        },
    },
    Entry {
        file: "host_details_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the host manager ---------------------------------------------------
    Entry {
        file: "hosts_page.rs",
        label: "host-manager.import",
        parity: Parity::Command {
            command: &["import"],
            mentions: "",
            note: "the manager's import opens the same checklist the menu's row does",
        },
    },
    Entry {
        file: "hosts_page.rs",
        label: "host-manager.details",
        parity: Parity::Command {
            command: &["show"],
            mentions: "",
            note: "the same values with the same sources",
        },
    },
    Entry {
        file: "hosts_page.rs",
        label: "host-manager.new",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "",
            note: "the new-bookmark form, with its preset row",
        },
    },
    Entry {
        file: "hosts_page.rs",
        label: "host-manager.keys-in-group",
        parity: Parity::Command {
            command: &["key", "status"],
            mentions: "--group",
            note: "the folder's checklist, row for row",
        },
    },
    // --- the import checklist ------------------------------------------------
    // The source step's **Program** choice: the checklist's buttons below answer
    // for the hosts the program holds, and this row answers for the choice of the
    // program itself.
    Entry {
        file: "import_dialog.rs",
        label: "import-dialog.program",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--from",
            note: "the four programs the row offers are `ImportSource`'s own names and the \
                   four importers `emt import --from NAME FILE` runs, through the same \
                   list in `emuterra_session::importers` — a word outside them is refused \
                   with the list; the fifth name, `emuterra`, is the shell's own route (the \
                   encrypted native export with its passphrase), which is why the panel \
                   leaves it out and `load_source` refuses it",
        },
    },
    Entry {
        file: "import_dialog.rs",
        label: "import-dialog.import",
        parity: Parity::Command {
            command: &["import"],
            mentions: "",
            note: "the checklist's Import writes the hosts that were ticked",
        },
    },
    Entry {
        file: "import_dialog.rs",
        label: "import-dialog.select-all-in-group",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--all",
            note: "the checklist ticks a whole group; `import --all` takes every host \
                   that was found",
        },
    },
    Entry {
        file: "import_dialog.rs",
        label: "import-dialog.apply-mapping",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--map",
            note: "the CSV's column mapping",
        },
    },
    Entry {
        file: "import_dialog.rs",
        label: "import-dialog.load",
        parity: Parity::Command {
            command: &["import"],
            mentions: "--from",
            note: "the file of the other program, named on the command line",
        },
    },
    Entry {
        file: "import_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "import_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the export panel ----------------------------------------------------
    // The panel's **Format** choice first: the row hands back the name the
    // command's `--format` takes, and the window and the command line read the same `ExportFormat`
    // list out of the exporters.
    Entry {
        file: "export_dialog.rs",
        label: "export-dialog.format",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--format",
            note: "the seven names are `emuterra_session::exporters::ExportFormat`'s own \
                   list, read from the enum on both sides, and `emt export --format \
                   NAME FILE` takes the word the row hands back — a name outside the seven \
                   is a usage fault (exit 2) that prints the seven; the panel's preview of \
                   what the file carries is the command's own `--json` answer, which names \
                   the hosts, the folders and the format it wrote",
        },
    },
    Entry {
        file: "export_dialog.rs",
        label: "button-export",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--format",
            note: "the seven formats",
        },
    },
    Entry {
        file: "export_dialog.rs",
        label: "export-dialog.include-passwords",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--with-passwords",
            note: "off by default on both sides",
        },
    },
    Entry {
        file: "export_dialog.rs",
        label: "export-dialog.write-them-in-plain-text",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--plaintext",
            note: "the second confirmation, and it is a refusal without it",
        },
    },
    Entry {
        file: "export_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the preset panels ---------------------------------------------------
    Entry {
        file: "preset_dialog.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["bookmark", "preset", "save"],
            mentions: "",
            note: "the preset's name is the argument",
        },
    },
    Entry {
        file: "preset_dialog.rs",
        label: "button-create",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "",
            note: "the new-host form's Create — a bookmark is created, and a preset \
                   is what a new bookmark starts from",
        },
    },
    Entry {
        file: "preset_dialog.rs",
        label: "preset-dialog.preset",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "--preset",
            note: "the new host's Preset select is the command's `--preset NAME`",
        },
    },
    Entry {
        file: "preset_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the folder's key panel ----------------------------------------------
    Entry {
        file: "folder_key_dialog.rs",
        label: "folder-key-dialog.use-this-file",
        parity: Parity::Command {
            command: &["key", "folder"],
            mentions: "--set",
            note: "the folder's choice is an existing private key file",
        },
    },
    Entry {
        file: "folder_key_dialog.rs",
        label: "folder-key-dialog.generate-for-this-folder",
        parity: Parity::Command {
            command: &["key", "folder"],
            mentions: "--generate",
            note: "a key generated for the folder, even under `ssh.key_scope = host`",
        },
    },
    Entry {
        file: "folder_key_dialog.rs",
        label: "folder-key-dialog.clear",
        parity: Parity::Command {
            command: &["key", "folder"],
            mentions: "--clear",
            note: "the folder goes back to the default",
        },
    },
    Entry {
        file: "folder_key_dialog.rs",
        label: "folder-key-dialog.browse",
        parity: Parity::Visual(
            "*Browse…* fills the form's *Key file* row from the operating system's own \
             file dialog, opened in the keys directory; the CLI's answer is the **key \
             path on the command line**: `emt key folder PATH --set KEY`",
        ),
    },
    Entry {
        file: "folder_key_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    // --- the folder's checklist ----------------------------------------------
    Entry {
        file: "key_batch_dialog.rs",
        label: "key-batch-dialog.run-button",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "",
            note: "the row's own button runs the host's operation — an install for a \
                   host without a key and a rotation for a host with one, which are \
                   `key install` and `key rotate`",
        },
    },
    Entry {
        file: "key_batch_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    // --- the Connect dialog -------------------------------------------------- Its
    // *Connect* row is at the end of this table: `emt ssh` is built, and the
    // panel and the command open the same session.
    //
    // The **Auth mode** choice: its three names are the schema's
    // `ssh.password_policy` allowed values, read out of the schema at the row, and
    // the shell writes that same key.
    Entry {
        file: "connect_dialog.rs",
        label: "connect-dialog.browse",
        parity: Parity::Visual(
            "*Browse…* fills the form's *Identity file* row from the operating system's \
             own file dialog, filtered for key files and opened in the person's `.ssh` \
             folder; the CLI's answer is the **key path on the command line**: \
             `emt ssh HOST --identity-file PATH`",
        ),
    },
    // The session editor's *Browse…* beside its key file: the same picker
    // as the form's, drawn by the window's sheet builder.
    Entry {
        file: "app.rs",
        label: "button-ok",
        parity: Parity::Visual(
            "*OK* in the queue's custom speed form sets the limit; the CLI reads the same value from the settings file (`transfer.speed_limit_kib`), which the window writes",
        ),
    },
    Entry {
        file: "app.rs",
        label: "connect-dialog.browse",
        parity: Parity::Visual(
            "*Browse…* in *Edit session* fills the host's *Identity file* from the              operating system's file dialog — a picker is a window's control; the CLI              names the key on the command line: `emt ssh HOST --identity-file PATH`",
        ),
    },
    Entry {
        file: "connect_dialog.rs",
        label: "connect-dialog.auth-mode",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "`emt config set ssh.password_policy NAME` writes the key the row's \
                   list is read from — one of `always`, `ask`, `never`, and a fourth word is \
                   refused (exit 8) naming the three — which is the one value both front \
                   ends fold with `ssh.save_passwords` through \
                   `emuterra_core::password::policy_from_settings`. What the shell leaves \
                   out is the row's scope: the panel's answer is **this session's** \
                   (`connect.rs::PasswordSetup::with_policy`), and a command takes the \
                   settings' policy for its own process",
        },
    },
    Entry {
        file: "connect_dialog.rs",
        label: "connect-dialog.save-as-bookmark",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "",
            note: "the switch that saves the session as a bookmark — the name is the \
                   argument and the values are the flags",
        },
    },
    Entry {
        file: "connect_dialog.rs",
        label: "connect-dialog.legacy-algorithms",
        parity: Parity::Command {
            command: &["bookmark", "add"],
            mentions: "--legacy-algorithms",
            note: "the switch that writes the host's own `legacy_algorithms` — the \
                   weak algorithms are the host's fact, and the flag is the same \
                   answer. The product's own `ssh.legacy_algorithms` still decides \
                   whether a host may ask at all",
        },
    },
    Entry {
        file: "connect_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the vault's panel ----------------------------------------------------
    Entry {
        file: "vault_dialog.rs",
        label: "button-create",
        parity: Parity::Command {
            command: &["vault", "init"],
            mentions: "",
            note: "the master password is asked for twice, on both sides",
        },
    },
    Entry {
        file: "vault_dialog.rs",
        label: "button-unlock",
        parity: Parity::Command {
            command: &["vault", "status"],
            mentions: "",
            note: "the store unlocks the vault when it is used; `vault status` opens \
                   it and says how many entries it holds",
        },
    },
    Entry {
        file: "vault_dialog.rs",
        label: "vault-dialog.remember",
        parity: Parity::Command {
            command: &["vault", "remember"],
            mentions: "",
            note: "the checkbox remembers the master password on this computer; \
                   `vault remember` does the same and `vault forget` undoes it",
        },
    },
    Entry {
        file: "vault_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the paste panel ------------------------------------
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.apply-all",
        parity: Parity::Visual(
            "the choice applies one answer to the rest of a batch in the window; the CLI              takes one answer for the whole command",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.keep-both",
        parity: Parity::Visual(
            "the answer to a name that is already there is the window's own; the CLI's              `get` and `put` refuse to overwrite unless told to",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.replace",
        parity: Parity::Visual(
            "the answer to a name that is already there is the window's own; the CLI's              `get` and `put` refuse to overwrite unless told to",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.skip",
        parity: Parity::Visual(
            "the answer to a name that is already there is the window's own; the CLI's              `get` and `put` refuse to overwrite unless told to",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual(
            "the answer to a name that is already there is the window's own; the CLI's              `get` and `put` refuse to overwrite unless told to",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.replace-newer",
        parity: Parity::Visual(
            "the window asks per name; on a command line `sftp.copy_mode = newer` (replace only when the source is newer) or `resume` (continue a shorter destination) answers for the whole command, set with `emt config set`",
        ),
    },
    Entry {
        file: "conflict_dialog.rs",
        label: "conflict-dialog.resume",
        parity: Parity::Visual(
            "the window asks per name; on a command line `sftp.copy_mode = newer` (replace only when the source is newer) or `resume` (continue a shorter destination) answers for the whole command, set with `emt config set`",
        ),
    },
    Entry {
        file: "transfer_confirm.rs",
        label: "transfer-confirm.background",
        parity: Parity::Visual(
            "the confirmation form belongs to the window; the CLI's `get` and `put` take the folder as the path argument and run at once, and the form's check boxes are the settings `sftp.confirm_transfer` and `sftp.transfer_background`",
        ),
    },
    Entry {
        file: "transfer_confirm.rs",
        label: "transfer-confirm.dont-ask",
        parity: Parity::Visual(
            "the confirmation form belongs to the window; the CLI's `get` and `put` take the folder as the path argument and run at once, and the form's check boxes are the settings `sftp.confirm_transfer` and `sftp.transfer_background`",
        ),
    },
    Entry {
        file: "transfer_confirm.rs",
        label: "button-cancel",
        parity: Parity::Visual(
            "the confirmation form belongs to the window; the CLI's `get` and `put` take the folder as the path argument and run at once, and the form's check boxes are the settings `sftp.confirm_transfer` and `sftp.transfer_background`",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.move-up",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue to reorder; the window orders waiting transfers",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.move-down",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue to reorder; the window orders waiting transfers",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.speed-limit",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue; `transfer.speed_limit_kib` and `transfer.when_done` set the same from the settings",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.when-done",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue; `transfer.speed_limit_kib` and `transfer.when_done` set the same from the settings",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.pause-all",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue to pause or resume as a whole",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.resume-all",
        parity: Parity::Visual(
            "the CLI runs one transfer set per command and has no standing queue to pause or resume as a whole",
        ),
    },
    Entry {
        file: "paste_dialog.rs",
        label: "paste-dialog.paste",
        parity: Parity::Command {
            command: &["paste-check"],
            mentions: "",
            note: "the analysis that guards the paste is the command's whole job: it \
                   prints the findings and exits 1 when there is one. The paste \
                   itself is the window's own — the CLI opens no session",
        },
    },
    Entry {
        file: "paste_dialog.rs",
        label: "paste-dialog.paste-without-the-newlines",
        parity: Parity::Command {
            command: &["paste-check"],
            mentions: "",
            note: "the command reports the `newline` finding that the button answers; \
                   flattening the text is the window's own, because the CLI has no \
                   session to paste into",
        },
    },
    Entry {
        file: "paste_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the tree's own panels ------------------- The move prompt's **folder
    // pick**: the prompt offers the folders that exist and the shell names one.
    Entry {
        file: "tree_menu.rs",
        label: "tree-menu.existing-folders",
        parity: Parity::Command {
            command: &["bookmark", "mv"],
            mentions: "--to",
            note: "the row lists the store's folders and its first choice, *top of tree*, is \
                   the flag's **empty** value; `emt bookmark mv NAME --to FOLDER` moves \
                   the bookmark to the folder it names and prints the pair back — the list \
                   itself is `emt folder ls`, and `emt folder add PROD/db` writes \
                   a folder the pick offers, parent named in the path",
        },
    },
    Entry {
        file: "tree_menu.rs",
        label: "button-save",
        parity: Parity::Visual(
            "the button that confirms the name the person typed. The shell's half of \
                   the same operations is `emt folder add`, `emt folder \
                   rename`, `emt bookmark mv` and `emt bookmark rename`",
        ),
    },
    Entry {
        file: "tree_menu.rs",
        label: "button-create",
        parity: Parity::Visual(
            "the button that confirms the name the person typed. The shell's half of \
                   the same operations is `emt folder add`, `emt folder \
                   rename`, `emt bookmark mv` and `emt bookmark rename`",
        ),
    },
    Entry {
        file: "tree_menu.rs",
        label: "tree-menu.rename-action",
        parity: Parity::Visual(
            "the button that confirms the name the person typed. The shell's half of \
                   the same operations is `emt folder add`, `emt folder \
                   rename`, `emt bookmark mv` and `emt bookmark rename`",
        ),
    },
    Entry {
        file: "tree_menu.rs",
        label: "tree-menu.move-action",
        parity: Parity::Visual(
            "the button that confirms the name the person typed. The shell's half of \
                   the same operations is `emt folder add`, `emt folder \
                   rename`, `emt bookmark mv` and `emt bookmark rename`",
        ),
    },
    Entry {
        file: "tree_menu.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the OSC 52 panel -----------------------------------
    Entry {
        file: "osc52.rs",
        label: "button-accept",
        parity: Parity::Visual(
            "accepting a clipboard a server asked for is the window's own: the CLI \
                   opens no session, so there is no program there to answer. The \
                   settings that decide it are `emt config get/set \
                   terminal.osc52_max_bytes`, `terminal.osc52_require_confirm` and \
                   `terminal.osc52_allow_read`",
        ),
    },
    Entry {
        file: "osc52.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the suggestion panel ------------------------------
    //
    // The CLI's half of the AI is `emt ai
    // explain|fix|command|translate|summarise` — it **prints** a suggestion and
    // runs nothing, which is the whole point of the panel's *Run here*: the
    // only place a command is typed into a session is the window, and only
    // after that click.
    Entry {
        file: "ai_panel.rs",
        label: "ai-panel.run-here",
        parity: Parity::Visual(
            "typing a command into a live session is the window's own: the CLI has \
             no session to type into, and it never runs a suggestion it prints \
            ",
        ),
    },
    Entry {
        file: "ai_panel.rs",
        label: "button-copy",
        parity: Parity::Visual(
            "a clipboard belongs to the window; the CLI's answer is printed on \
             standard output, which the caller may pipe wherever it likes",
        ),
    },
    Entry {
        file: "ai_panel.rs",
        label: "button-edit",
        parity: Parity::Visual(
            "the field that changes the command before it is typed is the window's \
             own editing; the CLI's text is the caller's to edit before it is sent",
        ),
    },
    Entry {
        file: "ai_panel.rs",
        label: "ai-panel.reject",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // --- the MCP activity panel ---------------------------------
    Entry {
        file: "mcp_activity.rs",
        label: "mcp-activity.close",
        parity: Parity::Visual(
            "closing a read-only panel is the window's own; the same decisions are \
             written to the audit log that `emt ai audit` prints",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "AI agent activity",
        parity: Parity::Command {
            command: &["ai", "audit"],
            mentions: "",
            note: "the window's panel lists the last 200 MCP tool calls of this window \
                   with their outcomes; `emt ai audit` prints the same decisions \
                   from the audit log",
        },
    },
    // --- the MCP confirmation panel ------------------------
    //
    // `send_input` is the one MCP tool that types into a **live program**, and
    // the panel is the person's decision. The CLI serves the MCP tools over the
    // window's IPC and sends nothing until *Allow*; a command cannot answer for
    // the person, so both buttons are the window's own.
    Entry {
        file: "ai_confirm.rs",
        label: "ai-confirm.refuse",
        parity: Parity::Visual(
            "refusing the confirmation is the person's; `emt mcp --stdio` \
             sends nothing when the window refuses",
        ),
    },
    Entry {
        file: "ai_confirm.rs",
        label: "ai-confirm.allow",
        parity: Parity::Visual(
            "allowing a `send_input` is a click in the window that owns the \
             session; the CLI's MCP server asks the window over IPC and has no \
             session to type into by itself",
        ),
    },
    Entry {
        file: "ai_confirm.rs",
        label: "ai-confirm.allow-session",
        parity: Parity::Visual(
            "the answer lasts as long as the agent's own connection, which only \
             the panel that asked it can say",
        ),
    },
    Entry {
        file: "ai_confirm.rs",
        label: "ai-confirm.allow-always",
        parity: Parity::Visual(
            "answers the panel; the entry it writes is `emt config set \
             ai.mcp.grants`",
        ),
    },
    // --- the AI palette -------------------------------------
    //
    // The rows' labels are the **catalogue keys** the window draws them from —
    // the window's text is translated, and a table that named the English words
    // would name a string the source no longer holds.
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.explain-last-command",
        parity: Parity::Command {
            command: &["ai", "explain"],
            mentions: "",
            note: "the CLI explains the text it is given (a file or standard input) \
                   and prints the answer; the window explains the pane's last \
                   command and never runs anything by itself",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.make-command",
        parity: Parity::Command {
            command: &["ai", "command"],
            mentions: "",
            note: "the CLI turns a request into a command and **prints** it; the \
                   window shows it in the suggestion panel for review, and only \
                   *Run here* types it into a session",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.fix-error",
        parity: Parity::Command {
            command: &["ai", "fix"],
            mentions: "",
            note: "the CLI fixes the text it is given and prints the suggestion; \
                   the window fixes the lines of output that carry the error \
                  ",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.explain-selection",
        parity: Parity::Command {
            command: &["ai", "explain"],
            mentions: "",
            note: "the same command as *Explain the last command*: the CLI has \
                   no selection, so the selection is the text it is given, and \
                   the window's selection is what it hands over",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.translate",
        parity: Parity::Command {
            command: &["ai", "translate"],
            mentions: "",
            note: "the CLI translates the text it is given; the window translates \
                   the selection or the output",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.summarise",
        parity: Parity::Command {
            command: &["ai", "summarise"],
            mentions: "",
            note: "the CLI summarises the text it is given; the window summarises \
                   the pane's output",
        },
    },
    Entry {
        file: "ai_palette.rs",
        label: "ai-palette.strengthen-prompt",
        parity: Parity::Visual(
            "the action **sends nothing** — it rewrites the previous prompt for \
             the person to read and to send themselves, so there is \
             no command that does it",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Close all tabs",
        parity: Parity::Command {
            command: &["close"],
            mentions: "--all",
            note: "every session tab closed at once, from the shell over the IPC; \
                   the window stays open",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Close tab",
        parity: Parity::Command {
            command: &["close"],
            mentions: "ID",
            note: "the row closes the tab the keyboard is in; `emt close ID` \
                   closes the tab the id names — the same tab, reached from the shell \
                   over the IPC",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Split into four",
        parity: Parity::Command {
            command: &["open"],
            mentions: "quad",
            note: "the row makes the focused pane a 2×2 grid; `emt open --layout \
                   quad` opens a tab whose panes are the same grid — the IPC reaches \
                   the window's own layout",
        },
    },
    // The **tile view** and MultiExec: a grid of the open tabs' panes is the
    // window's own geometry — the CLI has no tabs to tile, and the IPC's
    // `OpenTab`/`layout` speaks about one window's panes. `emt open
    // --layout quad` is the closest command, and it is a **tab's** quad, not the
    // grid; each row below says so rather than pretending otherwise.
    Entry {
        file: "menu_bar.rs",
        label: "Tile tabs — 2 columns",
        parity: Parity::Visual(
            "the tile grid is the window's own: one tile per open tab, in a grid the \
             window sizes. The command line opens sessions one at a time and has no \
             tabs to tile; `emt open --layout quad` cuts **one tab's** panes, \
             which is the Split menu's feature and not this one",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Tile tabs — 2 rows",
        parity: Parity::Visual(
            "the tile grid's second preset: one tile per open tab, two rows. No \
             command has a window, and the grid is a view over tabs the command line \
             does not own",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Tile tabs — 2×2",
        parity: Parity::Visual(
            "the tile grid's 2×2 preset: four tiles per page, with the window's own \
             page arrows past that. A window-only view",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Tile tabs — 3×3",
        parity: Parity::Visual(
            "the tile grid's 3×3 preset: nine tiles per page, paged by the grid's \
             arrows and wheel. A window-only view",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Tile tabs — 4×4",
        parity: Parity::Visual(
            "the tile grid's 4×4 preset: sixteen tiles per page, paged past that. A \
             window-only view",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Multi-execution mode",
        parity: Parity::Visual(
            "*Multi-execution mode*: the same grid with every tab selected and the \
             broadcast on, so one keystroke reaches every tile. The command line's \
             `emt run` sends one command to many hosts — the same job done once, \
             not a mode a person can type in",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Single view",
        parity: Parity::Visual(
            "leaves the grid and returns to the tab the window was on; the command \
             line has no view to leave",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "New session…",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the row opens the connect panel and then a session; `emt ssh \
                   HOST` opens the same session in the terminal you are in, and \
                   `emt ssh --gui HOST` opens it as a tab of the running window",
        },
    },
    // The connect form's **edit** answers with *Save*: it writes the host's
    // bookmark and opens no session.
    Entry {
        file: "connect_dialog.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["bookmark", "edit"],
            mentions: "",
            note: "the edit form writes the host's bookmark; `emt bookmark edit` \
                   changes the same fields and writes the same file",
        },
    },
    Entry {
        file: "connect_dialog.rs",
        label: "button-connect",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the same session: the panel asks for the host and the password in \
                   the window, and `emt ssh HOST` asks for the same credentials \
                   in the terminal",
        },
    },
    // The Files page's **More** button and the Transfers panel's four
    // buttons: the window's own doors over the same actions the CLI has.
    Entry {
        file: "chrome.rs",
        label: "files-tool.more",
        parity: Parity::Visual(
            "the button opens the menu that holds the pane's other commands;              the CLI has the commands themselves (, )              and no menu to open them from",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "Session",
        parity: Parity::Visual(
            "the toolbar's *Session* opens a **local shell** in the window, and \
             the command line opens no session of its own",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "Sessions",
        parity: Parity::Visual(
            "the toolbar's *Sessions* filters the **sidebar** as well, and the \
             CLI has no sidebar",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "View",
        parity: Parity::Visual(
            "the toolbar's *View* clears the **scrollback** of a session, and \
             the CLI opens no session",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "Split",
        parity: Parity::Visual(
            "the toolbar's *Split* opens the **four-mode menu**, and \
             the three cuts it offers are changes of a **live window's** geometry; \
             the CLI reaches a window's layout only when it opens a tab (`emt \
             open --layout`)",
        ),
    },
    // *Tunneling* opens the tunnels panel — the same action as the menu's
    // *Port forwarding…* row, whose command is `emt tunnel`.
    Entry {
        file: "chrome.rs",
        label: "Close all",
        parity: Parity::Command {
            command: &["close"],
            mentions: "--all",
            note: "every session tab closed at once, from the shell over the IPC; \
                   the window stays open",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "Tunnels",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "ls",
            note: "the second label for the tunnels panel: the same \
                   action and the same `tunnels.toml` the menu's row and \
                   `emt tunnel` reach",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "MultiExec",
        parity: Parity::Visual(
            "the toolbar's *MultiExec* opens the **grid of tiles** — one tile per \
             tab, each the tab's focused pane — and sends every keystroke to the \
             selected tiles. The command line has no window and no tiles; \
             `emt run` sends one command to many hosts, which is the same job \
             done once rather than a mode a person can type in",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "Settings",
        parity: Parity::Command {
            command: &["config"],
            mentions: "set",
            note: "the toolbar's *Settings* opens the same Preferences panel as the \
                   menu's row, and `emt config set` writes the same file the \
                   panel writes",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "Help",
        parity: Parity::Command {
            command: &[],
            mentions: "",
            note: "the command's own help",
        },
    },
    Entry {
        file: "menu_bar.rs",
        label: "Exit",
        parity: Parity::Visual(
            "ending the window is the window's own; the command line ends when \
             the command ends",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Copy",
        parity: Parity::Visual(
            "the copy is a **selection** of a pane, and the CLI has no pane to \
             select in",
        ),
    },
    // The host menu's *Show the files*: the row opens the window's **Files**
    // surface for that host. The CLI has no window to open it in — its way to
    // that host's files is `emt connect` (the session) and `emt sftp`
    // (the files themselves) — so the claim is written down rather than left as
    // a gap. The Files page's **More** menu: the menu that holds the pane's
    // commands which do not fit in the row of icons. The commands are the
    // window's own and the CLI has them as commands.
    Entry {
        file: "context_menu.rs",
        label: "Download…",
        parity: Parity::Command {
            command: &["get"],
            mentions: "",
            note: "the same files fetched by the same engine — `emt get                    HOST:REMOTE LOCAL`. The window asks with the operating                    system's Save dialog where the file goes",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Upload…",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the same files sent by the same engine — `emt put                    LOCAL... HOST:REMOTE`. The window asks with the operating                    system's Open dialog which files to send",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Upload folder…",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the same folder sent as a tree by the same engine —                    `emt put LOCAL_FOLDER HOST:REMOTE`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Copy (F5)",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the selection copied into the other pane is the same transfer                    the command makes — `emt put LOCAL... HOST:REMOTE`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Move (F6)",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the selection moved into the other pane is the same transfer                    the command makes, with the source removed afterwards",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Sync… (F9)",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "",
            note: "the same sync of two folders, with the same plan — `emt sync SRC DST`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Properties…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "ls",
            note: "the entry's own facts are the listing's — `emt sftp HOST                    ls` reads them and the button shows them",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Permissions…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "ls",
            note: "the entry's permissions are the listing's own — `emt sftp                    HOST ls` reads them and the button shows them",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Edit…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "ls",
            note: "the entry's own editor is the window's; the CLI reads the                    entry over `emt sftp HOST ls`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Open in Files",
        parity: Parity::Visual(
            "the row opens the Files surface in the **window** for that host, and \
             the CLI has no window to open it in: `emt connect` reaches the \
             host and `emt sftp` moves its files",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Paste",
        parity: Parity::Visual(
            "the paste is written into a **pane**, and the CLI has no pane to \
             write into",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Paste and import",
        parity: Parity::Visual(
            "the paste that asks the window to import what it pastes is the \
             pane's own; the CLI's half is `emt paste-check`, which makes \
             the same analysis before a risky paste is confirmed",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Select all",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "context_menu.rs",
        label: "Select word",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "context_menu.rs",
        label: "Select line",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "context_menu.rs",
        label: "Select to line start",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "context_menu.rs",
        label: "Select to line end",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "context_menu.rs",
        label: "Copy as HTML",
        parity: Parity::Visual(
            "the copy is a **selection** of a pane, and the CLI has no pane to \
             select in",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Copy with colors",
        parity: Parity::Visual(
            "the copy is a **selection** of a pane, and the CLI has no pane to \
             select in",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Clear scrollback",
        parity: Parity::Visual(
            "the scrollback belongs to a **session**, and the CLI opens no \
             session",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Find…",
        parity: Parity::Visual(
            "the search is a **pane's** own, and the CLI has no pane to search \
             in",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Split here",
        parity: Parity::Visual(
            "cutting the pane under the pointer is a change of a **live \
             window's** geometry; no command cuts a pane of a running window",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Split vertically",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI \
             reaches a window's layout only when it opens a tab (`emt open \
             --layout`)",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Split vertically",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI \
             reaches a window's layout only when it opens a tab (`emt open \
             --layout`)",
        ),
    },
    Entry {
        file: "menu_bar.rs",
        label: "Split horizontally",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI \
             reaches a window's layout only when it opens a tab (`emt open \
             --layout`)",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Split horizontally",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI \
             reaches a window's layout only when it opens a tab (`emt open \
             --layout`)",
        ),
    },
    // The toolbar *Split* menu's four rows. The three that already existed keep the
    // rows above; these are the two new labels plus tab actions whose process-local
    // state cannot be named by a CLI command.
    Entry {
        file: "context_menu.rs",
        label: "Single terminal mode",
        parity: Parity::Visual(
            "closing the other panes of a **live tab** is the window's own \
             geometry; `emt close ID` closes a whole tab, not a pane",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Split into four",
        parity: Parity::Command {
            command: &["open"],
            mentions: "quad",
            note: "the row makes the focused pane a 2×2 grid; `emt open --layout \
                   quad` opens a tab whose panes are the same grid — the IPC reaches \
                   the window's own layout",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Broadcast to this tab",
        parity: Parity::Visual(
            "the set of tabs a broadcast reaches is the **window's** own; \
             `emt broadcast --all` writes to every pane of the running window, \
             and no command selects tabs",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Reopen closed tab",
        parity: Parity::Visual(
            "the ten-entry history belongs to this window process and is deliberately \
             memory-only; a CLI process has no safe way to name or reopen another \
             window's closed session",
        ),
    },
    // The tab label and colour are mutations of one live window's own layout.
    // `emt tabs` lists those tabs, but the CLI has no per-tab layout mutation
    // command and cannot safely target a tab in another window by display position.
    Entry {
        file: "context_menu.rs",
        label: "Rename tab…",
        parity: Parity::Visual(
            "the label belongs to one tab in the running window's persisted layout; \
             the CLI has no targeted tab-label mutation command",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "&Tab color",
        parity: Parity::Visual(
            "the submenu's per-tab colour choices mutate the running window's persisted \
             layout; the CLI has no targeted tab-colour mutation command",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Close all tabs",
        parity: Parity::Command {
            command: &["close"],
            mentions: "--all",
            note: "every session tab closed at once, from the shell over the IPC; \
                   the window stays open",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Close tab",
        parity: Parity::Command {
            command: &["close"],
            mentions: "ID",
            note: "the row closes the tab it was opened on; `emt close ID` closes \
                   the tab the id names — the same tab, reached from the shell over the \
                   IPC",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Syntax highlighting",
        parity: Parity::Command {
            command: &["syntax"],
            mentions: "",
            note: "the submenu's rows are the user's own definitions, and `emt \
                   syntax ls` lists the same ones — the built-in ones and the eight \
                   user slots",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Syntax definitions…",
        parity: Parity::Command {
            command: &["syntax"],
            mentions: "import",
            note: "the panel opens the editor of the user's own definition; `emt \
                   syntax import` writes a definition into a user slot and `emt \
                   syntax export` reads one out of it",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Move to new window",
        parity: Parity::Visual(
            "moving a tab's pane into a new **window of this process** is the window's \
             own: the IPC has no command that takes a pane out of a tab",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Move to window…",
        parity: Parity::Visual(
            "moving a pane into another **window of this process** is the \
             window's own, and no IPC command reaches it",
        ),
    },
    // The two rows of the prompts. They act on **a live pane's** screen.
    Entry {
        file: "context_menu.rs",
        label: "Mark prompt",
        parity: Parity::Visual(
            "the mark is a **live pane's** own row, and the CLI has no pane to \
             mark",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Re-run last command",
        parity: Parity::Visual(
            "the command is read off a **live pane's** screen, and the CLI has \
             no pane to read it from",
        ),
    },
    // *Ask AI…* is **built** — it opens the AI palette over the pane's
    // **selection**. The palette's seven rows are the seven actions, five of
    // which have an `emt ai …` command, and the CLI has no selection: the
    // text it explains is the file or the standard input it is given. The row
    // itself is therefore a command row, through the action the palette's
    // fourth row names as its counterpart.
    Entry {
        file: "context_menu.rs",
        label: "Ask AI…",
        parity: Parity::Command {
            command: &["ai", "explain"],
            mentions: "",
            note: "the row opens the AI palette over the pane's selection; the CLI \
                   has no selection, so `emt ai explain` explains the file or \
                   the standard input it is given, and both print the answer and run \
                   nothing",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Connect",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the host's menu row opens the same session the Connect dialog \
                   opens; `emt ssh HOST` opens it in the terminal and `emt \
                   open HOST` opens it as a tab of the running window",
        },
    },
    // The tunnel row's menu and the split menu's choice.
    Entry {
        file: "context_menu.rs",
        label: "Start",
        parity: Parity::Command {
            command: &["tunnel", "start"],
            mentions: "",
            note: "the row starts the tunnel of the row; `emt tunnel start` starts one by name",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Stop",
        parity: Parity::Command {
            command: &["tunnel", "stop"],
            mentions: "",
            note: "the row stops the tunnel of the row; `emt tunnel stop` stops one by name",
        },
    },
    // The tunnel row's Edit and Delete.
    Entry {
        file: "context_menu.rs",
        label: "Edit tunnel…",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "add",
            note: "the row opens the add form prefilled and *Save* replaces the entry of \
                   `tunnels.toml`; the command line does the same in two steps: \
                   `emt tunnel rm NAME` and then `emt tunnel add --name NAME ...` \
                   (`add` never overwrites). **Exemption:** restarting a running tunnel \
                   after the save is the window's — a foreground `tunnel start` is its own process",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Delete tunnel…",
        parity: Parity::Command {
            command: &["tunnel", "rm"],
            mentions: "",
            note: "the row asks and removes the entry of `tunnels.toml` through the same \
                   store call as `emt tunnel rm NAME`; the window also stops a running \
                   tunnel first, which a foreground command does not own",
        },
    },
    // The macro row's menu and the Macros panel's panels.
    Entry {
        file: "context_menu.rs",
        label: "Play macro",
        parity: Parity::Command {
            command: &["macro", "play"],
            mentions: "",
            note: "the row plays the macro into the focused pane; `emt macro play NAME` \
                   plays one into a pane of a running window",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Edit macro…",
        parity: Parity::Command {
            command: &["macro", "import"],
            mentions: "force",
            note: "the row opens the macro's steps in an editor and *Save* writes the file \
                   through the store; the command line edits the same file \
                   (`emt macro export NAME FILE`, edit, `emt macro import FILE --force`). \
                   **Exemption:** a list editor with move up/down is the window's own",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Rename macro…",
        parity: Parity::Command {
            command: &["macro", "import"],
            mentions: "force",
            note: "the row writes the macro under the new name and removes the old file; the \
                   command line has no `rename`: `emt macro export OLD FILE`, then \
                   `emt macro import FILE` under the new name and `emt macro rm OLD`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Duplicate macro",
        parity: Parity::Visual(
            "the row saves a copy of the macro under `<name>-copy`; the command line has no \
             `copy`, and the same result is `emt macro export NAME FILE` followed by \
             `emt macro import FILE` — a copy needs a new name, which is the window's \
             to invent and the command line's to be given",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Export macro…",
        parity: Parity::Command {
            command: &["macro", "export"],
            mentions: "",
            note: "the row asks for a file and writes the macro's own format through \
                   `macro_text`, the same text `emt macro export NAME FILE` writes",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Delete macro…",
        parity: Parity::Command {
            command: &["macro", "rm"],
            mentions: "",
            note: "the row asks first and removes the file through the same store call as \
                   `emt macro rm NAME`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New pane: bookmark…",
        parity: Parity::Visual(
            "which host a split's new pane connects to is a choice of the window's own \
             panes; the command line has no panes, and `emt ssh NAME` opens a \
             bookmark or an alias itself",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "New pane: same host",
        parity: Parity::Visual(
            "which kind of pane a split opens is a choice of the window's own panes; \
             the command line has no panes, and `emt ssh` opens the host itself",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "New pane: local shell",
        parity: Parity::Visual(
            "which kind of pane a split opens is a choice of the window's own panes; \
             the command line has no panes",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Duplicate",
        parity: Parity::Command {
            command: &["bookmark", "cp"],
            mentions: "",
            note: "the row copies the host under another name; `emt bookmark cp` \
                   copies a bookmark under another name",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Rename…",
        parity: Parity::Command {
            command: &["bookmark", "rename"],
            mentions: "",
            note: "the host's rename and the folder's rename — `emt bookmark \
                   rename` and `emt folder rename`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Move to folder…",
        parity: Parity::Command {
            command: &["bookmark", "mv"],
            mentions: "",
            note: "the row moves the host into a folder; `emt bookmark mv` moves \
                   a bookmark into a folder",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Duplicate…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "cp",
            note: "the panel asks for the copy's name and the worker copies the file \
                   on the server (`copy-data`, else through the client); \
                   `emt sftp HOST cp SRC DST` does the same with one file",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Delete…",
        parity: Parity::Command {
            command: &["bookmark", "rm"],
            mentions: "",
            note: "the host's delete and the folder's delete — `emt bookmark rm` \
                   and `emt folder rm`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Edit session…",
        parity: Parity::Command {
            command: &["bookmark", "edit"],
            mentions: "",
            note: "the row opens the host's own panel — the host's fields and its \
                   password; the same fields are `emt bookmark edit` and \
                   `emt show`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Rotate key…",
        parity: Parity::Command {
            command: &["key", "rotate"],
            mentions: "",
            note: "the same five steps, over the same key, with the same rule that no \
                   step can lock the person out",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "&Server keys…",
        parity: Parity::Command {
            command: &["key", "remote"],
            mentions: "",
            note: "the keys a host's account accepts: `key remote list`, `add` and `remove`, with the same re-read, backup and lock-out rules",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "&Server keys for this folder…",
        parity: Parity::Command {
            command: &["key", "remote"],
            mentions: "",
            note: "the same operation across a folder's hosts: `key remote add|remove --group FOLDER`, previewed with `--dry-run`",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Forget password",
        parity: Parity::Command {
            command: &["secret", "rm"],
            mentions: "",
            note: "the value is taken out of the store",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Install key…",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "",
            note: "the `ssh-copy-id` case: a host that uses a password",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New session in this folder…",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the row opens a session on a host of the folder; `emt ssh \
                   HOST` opens the same session",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New subfolder…",
        parity: Parity::Command {
            command: &["folder", "add"],
            mentions: "",
            note: "the folder is made in the folder the tree is in, and `emt \
                   folder add` makes it",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Rotate keys in group…",
        parity: Parity::Command {
            command: &["key", "rotate"],
            mentions: "",
            note: "the row rotates the keys of a **group**, one host after the other; \
                   `emt key rotate HOST` rotates the key of one host — the same \
                   five steps",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Install key in group…",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "",
            note: "the row installs a key on every host of a **group** that has none; \
                   `emt key install HOST` does it for one host — the same run",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Folder key…",
        parity: Parity::Command {
            command: &["key", "folder"],
            mentions: "",
            note: "the folder's key is the same file the panel writes; `emt key \
                   folder PATH` chooses it or makes one",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New session…",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the empty tree's row opens a session on a host; `emt ssh \
                   HOST` opens the same session",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Upload folder…",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the menu asks which folder to send with the operating system's \
                   own directory dialog and queues it as a tree; `emt put` \
                   uploads the same folder with the same engine",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New folder…",
        parity: Parity::Command {
            command: &["folder", "add"],
            mentions: "",
            note: "the same folder the command makes",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Sort by: Manual order",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "the row writes `ui.sidebar_sort = manual` through the writer \
                   `emt config set ui.sidebar_sort manual` uses",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Sort by: Name A–Z",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "the row writes `ui.sidebar_sort = name` through the writer \
                   `emt config set ui.sidebar_sort name` uses",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Sort by: Name Z–A",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "the row writes `ui.sidebar_sort = name-desc` through the writer \
                   `emt config set ui.sidebar_sort name-desc` uses",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Sort by: Host",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "the row writes `ui.sidebar_sort = host` through the writer \
                   `emt config set ui.sidebar_sort host` uses",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Import from SSH config…",
        parity: Parity::Command {
            command: &["import"],
            mentions: "",
            note: "the checklist the menu's row opens, with the hosts it found",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "command_palette",
        parity: Parity::Visual(
            "the command palette is a searchable list over the window's own menu \
             and toolbar actions; each of those actions has its own row in this \
             table, and the command line has no window to open a list in",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "quit",
        parity: Parity::Visual(
            "ending the window is the window's own; the command line ends when \
             the command ends",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "close_tab",
        parity: Parity::Command {
            command: &["close"],
            mentions: "ID",
            note: "the same tab, closed from the shell over the IPC",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "split_vertical",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI opens \
             a tab with a layout (`emt open --layout`) but does not cut \
             the pane under the keyboard",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "split_horizontal",
        parity: Parity::Visual(
            "a split is a change of a **live window's** geometry; the CLI opens \
             a tab with a layout (`emt open --layout`) but does not cut \
             the pane under the keyboard",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "session_browser",
        parity: Parity::Visual("the browser filters the **sidebar**, and the CLI has no sidebar"),
    },
    // The four keys of the prompts.
    Entry {
        file: "keybinds.rs",
        label: "prev_prompt",
        parity: Parity::Visual(
            "the jump is a **live pane's** own view, and the CLI has no pane to \
             scroll",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "next_prompt",
        parity: Parity::Visual(
            "the jump is a **live pane's** own view, and the CLI has no pane to \
             scroll",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "new_window",
        parity: Parity::Visual(
            "a second window is a thing only a window has; the command line's door to it \
             is `emt open --new-window`, which asks the running window for one",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "reload_ssh_config",
        parity: Parity::Visual(
            "it refreshes the **window's sidebar** from the config; every \
             `emuterra` command reads the config afresh when it runs, so there is \
             nothing for the command line to reload",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "rerun",
        parity: Parity::Visual(
            "the command is read off a **live pane's** screen, and the CLI has \
             no pane to read it from",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "mark_prompt",
        parity: Parity::Visual(
            "the mark is a **live pane's** own row, and the CLI has no pane to \
             mark",
        ),
    },
    // The three keyboard paths into the chrome have no command, for the same
    // reason the tab and pane cycles have none — they move a **live window's**
    // keyboard. `emt keybinds list` prints the rows, and `emt --help`
    // prints the commands that do the things these keys reach.
    Entry {
        file: "keybinds.rs",
        label: "open_menu_bar",
        parity: Parity::Visual(
            "the menu bar is the window's own chrome; the commands behind its rows \
             are printed by `emt --help`, and `emt keybinds list` names \
             the key",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "focus_region",
        parity: Parity::Visual(
            "moving the keyboard between the window's regions is the window's own; \
             the CLI has no window to move it in",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "focus_region_back",
        parity: Parity::Visual(
            "moving the keyboard between the window's regions is the window's own; \
             the CLI has no window to move it in",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "sidebar_toggle",
        parity: Parity::Visual("the sidebar is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "search",
        parity: Parity::Visual(
            "the search is a **pane's** own, and the CLI has no pane to search \
             in",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "broadcast",
        parity: Parity::Command {
            command: &["broadcast"],
            mentions: "--all",
            note: "the same text into every pane of the running window — the IPC \
                   reaches it",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "parallel",
        parity: Parity::Command {
            command: &["run"],
            mentions: "",
            note: "the same panel and the same run over the same hosts and the same \
                   command",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "tunnels",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "ls",
            note: "the same tunnels in the same file",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "new_tab",
        parity: Parity::Visual(
            "a **new empty local tab** is the window's own; `emt open \
             HOST` opens a tab for a host",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "next_tab",
        parity: Parity::Visual("the focus cycle of the tabs is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "prev_tab",
        parity: Parity::Visual("the focus cycle of the tabs is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "next_pane",
        parity: Parity::Visual("the focus cycle of the **panes** is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "prev_pane",
        parity: Parity::Visual("the focus cycle of the **panes** is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "swap_pane_next",
        parity: Parity::Visual("swapping two panes is a change of a **live window's** geometry"),
    },
    Entry {
        file: "keybinds.rs",
        label: "swap_pane_prev",
        parity: Parity::Visual("swapping two panes is a change of a **live window's** geometry"),
    },
    Entry {
        file: "keybinds.rs",
        label: "detach_pane",
        parity: Parity::Visual(
            "detaching a pane into another **window** is the window's own, and \
             no IPC command reaches it",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "paste",
        parity: Parity::Command {
            command: &["paste-check"],
            mentions: "",
            note: "the analysis of a paste is the same one the window makes before it \
                   asks; the paste itself is written into a **pane**, and the CLI has \
                   no pane",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "copy",
        parity: Parity::Visual(
            "the copy is a **selection** of a pane, and the CLI has no pane to \
             select in",
        ),
    },
    // The **copy mode**. It is the window's own mode over a live pane's
    // text — a cursor, a selection and a keyboard that the program never
    // sees — and the CLI has no pane and no keyboard to give away.
    Entry {
        file: "keybinds.rs",
        label: "copy_mode",
        parity: Parity::Visual(
            "copy mode is a **pane's** own mode over its text, and the CLI has \
             no pane to move a cursor in",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "select_all",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "keybinds.rs",
        label: "select_to_line_start",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "keybinds.rs",
        label: "select_to_line_end",
        parity: Parity::Visual("the selection is a **pane's** own, and the CLI has no pane"),
    },
    Entry {
        file: "keybinds.rs",
        label: "clear_scrollback",
        parity: Parity::Visual(
            "the scrollback belongs to a **session**, and the CLI opens no \
             session",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "quick_connect",
        parity: Parity::Command {
            command: &["open"],
            mentions: "",
            note: "the search box's Connect row opens a tab for the host; `emt open HOST` opens the \
                   same tab over the IPC",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "zoom_in",
        parity: Parity::Visual("the zoom is a change of the **terminal's** own size"),
    },
    Entry {
        file: "keybinds.rs",
        label: "zoom_out",
        parity: Parity::Visual("the zoom is a change of the **terminal's** own size"),
    },
    Entry {
        file: "keybinds.rs",
        label: "zoom_reset",
        parity: Parity::Command {
            command: &["config"],
            mentions: "set",
            note: "the reset writes the schema's **default** font size into \
                   `settings.toml`, and `emt config set` writes the same file \
                   the same way",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "overlay",
        parity: Parity::Visual(
            "the overlay is the window's own — it draws the profile and the \
             frames over the terminal",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "help",
        parity: Parity::Command {
            command: &[],
            mentions: "",
            note: "the command's own help",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "files_copy",
        parity: Parity::Visual(
            "the file pane is the window's own; the CLI moves the same files \
             with `emt put`, `emt get` and `emt sftp`",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_move",
        parity: Parity::Visual(
            "the file pane is the window's own; the CLI moves the same files \
             with `emt put`, `emt get` and `emt sftp`",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_rename",
        parity: Parity::Visual(
            "the file pane is the window's own; the CLI moves the same files \
             with `emt put`, `emt get` and `emt sftp`",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_new_folder",
        parity: Parity::Visual(
            "the file pane is the window's own; the CLI moves the same files \
             with `emt put`, `emt get` and `emt sftp`",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_delete",
        parity: Parity::Visual(
            "the file pane is the window's own; the CLI moves the same files \
             with `emt put`, `emt get` and `emt sftp`",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_download",
        parity: Parity::Command {
            command: &["get"],
            mentions: "get",
            note: "the same download of the same file; `emt get HOST:REMOTE LOCAL` \
                   moves it with the engine the queue uses",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "files_upload",
        parity: Parity::Command {
            command: &["put"],
            mentions: "put",
            note: "the same upload; `emt put LOCAL HOST:REMOTE` moves the paths \
                   with the atomic replace the queue uses",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "files_new_file",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "touch",
            note: "the same empty file over the same connection; `emt sftp HOST \
                   touch PATH` makes it",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "files_copy_path",
        parity: Parity::Visual(
            "the clipboard is the window's own; `emt sftp HOST ls` prints the \
             same full paths",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_path_to_terminal",
        parity: Parity::Visual(
            "typing at the prompt of an open terminal is the window's own; the \
             command line has no prompt to type into",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_path_menu",
        parity: Parity::Visual(
            "the path box's drop-down is a window control; `emt sftp HOST cd` \
             and `pwd` take a path directly",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_refresh",
        parity: Parity::Visual(
            "the listing of the pane is the window's own; `emt sftp HOST \
             ls` lists the same directory",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_hidden",
        parity: Parity::Visual("which files the pane shows is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_select_all",
        parity: Parity::Visual("the selection is the file pane's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_invert",
        parity: Parity::Visual("the selection is the file pane's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_filter",
        parity: Parity::Visual("the filter of the file pane is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_path",
        parity: Parity::Visual("the path row of the file pane is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_parent",
        parity: Parity::Visual("the path row of the file pane is the window's own"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_sync",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "",
            note: "the same sync of two folders, with the same plan",
        },
    },
    Entry {
        file: "keybinds.rs",
        label: "files_sort",
        parity: Parity::Visual(
            "the sort of the file pane is the window's own; `emt sftp HOST \
             ls` lists the same directory",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_page_new_folder",
        parity: Parity::Visual("the Commander key of the Files page is the window's own; `emt sftp HOST` has the same operations"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_page_delete",
        parity: Parity::Visual("the Commander key of the Files page is the window's own; `emt sftp HOST` has the same operations"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_select_next",
        parity: Parity::Visual("the Commander key of the Files page is the window's own; `emt sftp HOST` has the same operations"),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_copy_selection",
        parity: Parity::Visual(
            "the copy of a selection is the file pane's own; `emt get` \
             moves a file",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "files_paste",
        parity: Parity::Visual(
            "the paste into a remote pane is the window's own; `emt put` \
             moves a file",
        ),
    },
    Entry {
        file: "keybinds.rs",
        label: "ai_palette",
        parity: Parity::Command {
            command: &["ai"],
            mentions: "explain",
            note: "the chord opens the palette, and the palette's seven rows are the \
                   seven `emt ai …` commands",
        },
    },
    Entry {
        file: "agent_forward_dialog.rs",
        label: "agent-forward.forward",
        parity: Parity::Visual(
            "forwarding the agent to a host is asked by the **remote** host and \
             answered in the window; no command forwards an agent",
        ),
    },
    Entry {
        file: "agent_forward_dialog.rs",
        label: "agent-forward.leave",
        parity: Parity::Visual(
            "leaving the key in the agent is the answer to that question, and \
             the question is the remote host's",
        ),
    },
    Entry {
        file: "agent_forward_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // The **notices** — the facts with a lifetime. A notice is a **fact**,
    // and the table says what the CLI does about each one.
    Entry {
        file: "app.rs",
        label: "notice.transfer-finished",
        parity: Parity::Visual(
            "a transfer's finish is a fact about the window's **Files page**, and \
             the CLI has no window to show it in: `emt transfer` starts and \
             stops transfers, and the queue's own record is the page's",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.deleted-undo",
        parity: Parity::Visual(
            "the notice restores a deletion from this window's process-local undo payload; \
             the CLI's remove commands run in a separate process and cannot access it",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.undo-conflict",
        parity: Parity::Visual(
            "an undo conflict is reported only while restoring this window's process-local \
             deletion payload",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.undo-complete",
        parity: Parity::Visual(
            "undo completion is reported only after this window restores its process-local \
             deletion payload",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.undo-failed",
        parity: Parity::Visual(
            "undo failure is reported while this window tries to restore its process-local \
             deletion payload",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.key-saved",
        parity: Parity::Command {
            command: &["key", "generate"],
            mentions: "",
            note: "the command writes the same key pair, in the same place, with \
                   the same rules — and the **fact** that it was written is the \
                   window's own, because the command prints what it wrote and \
                   the window shows it in its corner",
        },
    },
    Entry {
        file: "app.rs",
        label: "notice.host-key-pinned",
        parity: Parity::Visual(
            "a host key is pinned by the person who **connects**, and the CLI has \
             no connection of its own: `emt known-hosts ls` reads the file \
             the answer wrote, and it never writes one",
        ),
    },
    Entry {
        file: "export_dialog.rs",
        label: "button-replace",
        parity: Parity::Command {
            command: &["export"],
            mentions: "--force",
            note: "replacing a file that is already there",
        },
    },
    Entry {
        file: "app.rs",
        label: "notice.run-finished",
        parity: Parity::Visual(
            "the end of a run whose panel was closed; `emt run` prints its rows itself",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.key-installed",
        parity: Parity::Visual(
            "the end of a run whose panel was closed; the command prints its own outcome",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.key-install-failed",
        parity: Parity::Visual(
            "the end of a run whose panel was closed; the command prints its own outcome",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.key-rotated",
        parity: Parity::Visual(
            "the end of a run whose panel was closed; the command prints its own outcome",
        ),
    },
    Entry {
        file: "app.rs",
        label: "notice.key-rotate-failed",
        parity: Parity::Visual(
            "the end of a run whose panel was closed; the command prints its own outcome",
        ),
    },
    // The **Commands page**'s own words.
    Entry {
        file: "commands_page.rs",
        label: "commands-page.summary-one",
        parity: Parity::Visual(
            "the summary counts the commands of a **live pane**, and the CLI has \
            no pane the IPC can reach — the *Terminal → Commands…* \
             menu row is the page's own door",
        ),
    },
    Entry {
        file: "commands_page.rs",
        label: "commands-page.summary-few",
        parity: Parity::Visual(
            "the summary counts the commands of a **live pane**, and the CLI has \
            no pane the IPC can reach — the *Terminal → Commands…* \
             menu row is the page's own door",
        ),
    },
    Entry {
        file: "commands_page.rs",
        label: "commands-page.summary-many",
        parity: Parity::Visual(
            "the summary counts the commands of a **live pane**, and the CLI has \
            no pane the IPC can reach — the *Terminal → Commands…* \
             menu row is the page's own door",
        ),
    },
    Entry {
        file: "commands_page.rs",
        label: "commands-page.detail",
        parity: Parity::Visual(
            "the status and the age are facts about a live pane's history, and \
             the CLI has no pane to read them from",
        ),
    },
    // The **Help page**'s search — the page's one control of its own. The
    // search is a **filter** over the table, and the table is printed from the
    // shell by the command that owns it.
    Entry {
        file: "chrome.rs",
        label: "help-page.search-placeholder",
        parity: Parity::Command {
            command: &["keybinds", "list"],
            mentions: "",
            note: "the search over the bindings is a **filter** over the same table, and the \
                   table is the shell's own: `emt keybinds list` prints it, and the page \
                   filters it — a search is not a second table",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "button-open",
        parity: Parity::Command {
            command: &["validate"],
            mentions: "",
            note: "the page's *Open* puts the cursor in the file the problem is in; \
                   `emt validate` names the same `file:line` and the same \
                   sentence — the opening of the file is the window's own",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "diagnostics-dialog.copy-location",
        parity: Parity::Visual(
            "the copy puts `file:line` on the clipboard, and the clipboard is \
             the window's own",
        ),
    },
    // The **page's own close control** — the `✕` in the header of the page
    // that is showing. It is **one** control for every page: the Settings
    // page, the Files page, the Help page, the Diagnostics page, the Commands
    // page and the others.
    Entry {
        file: "chrome.rs",
        label: "button-close",
        parity: Parity::Visual(
            "closing a **page** is the window's own: the CLI has no window and \
             no page to close, and `emt close` closes the **window** — a \
             page is the window's own tab, and the tab's cross is the same door",
        ),
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.move.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mv",
            note: "the Files tab's Move on the server is the same SFTP rename \
                   (`emt sftp HOST mv OLD NEW` takes a path); a move of a local \
                   file is the shell's `mv`, which the command line does not repeat",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.rename.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mv",
            note: "the same rename of the same entry over the same connection; \
                   `emt sftp HOST mv OLD NEW` is the command's own spelling of \
                   it",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.new-file.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "touch",
            note: "the same empty file made over the same connection, refused when \
                   the name is taken; `emt sftp HOST touch PATH` is the \
                   command's own spelling of it (the window then offers to edit it)",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.duplicate.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "cp",
            note: "the same copy of the same file over the same connection; \
                   `emt sftp HOST cp SRC DST` copies one file to a new name",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.new-folder.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mkdir",
            note: "the same folder, made in the same directory over the same \
                   connection",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.delete.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "rm",
            note: "the same removal of the same entry over the same connection",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.chmod.button",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "chmod",
            note: "the same mode, set over the same connection",
        },
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "file-ops.filter.button",
        parity: Parity::Visual(
            "the filter narrows the **pane's own listing** — the entries whose name \
             holds the text — and the command line has no such filter: \
             `emt sftp HOST ls PATH` lists the directory the path names, and \
             the path is what narrows it",
        ),
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "file_ops_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "host-key.accept-and-save",
        parity: Parity::Command {
            command: &["known-hosts", "add"],
            mentions: "",
            note: "the same fingerprint check and the same file; `emt \
                   known-hosts add HOST` compares the fingerprint and writes it",
        },
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "host-key.accept-once",
        parity: Parity::Visual(
            "connecting **once** is the connect's own decision, and the command \
             line's connect asks through the store of its own",
        ),
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "host-key.replace",
        parity: Parity::Command {
            command: &["known-hosts", "add"],
            mentions: "",
            note: "the row replaces the key that changed; the command compares the \
                   fingerprint first and refuses a key it cannot explain",
        },
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "host-key.connect-anyway",
        parity: Parity::Visual(
            "the answer to a question about a **changed** key is a person's; \
             the command line's connect never connects around a changed key",
        ),
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "host-key.reject",
        parity: Parity::Visual("rejecting the key cancels the connect, the window's own"),
    },
    Entry {
        file: "host_key_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "kbdint_dialog.rs",
        label: "kbdint-dialog.use-saved",
        parity: Parity::Command {
            command: &["secret", "get"],
            mentions: "--reveal",
            note: "the button sends the stored password; `emt secret get HOST \
                   --reveal` prints the value of a stored secret — and the CLI never \
                   prints one without the flag",
        },
    },
    Entry {
        file: "kbdint_dialog.rs",
        label: "kbdint-dialog.send",
        parity: Parity::Visual(
            "the answer to the server's question is typed by a person, and the \
             command line answers it in its own terminal",
        ),
    },
    Entry {
        file: "kbdint_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "kbdint_dialog.rs",
        label: "password-dialog.remember",
        parity: Parity::Command {
            command: &["secret", "set"],
            mentions: "",
            note: "the same decision on the same store: `emt secret set` writes the \
                   host's password, and the command line's keyboard-interactive answer is \
                   remembered by the **policy** it shares with the window \
                   (`ssh.save_passwords`, `--no-password-save`), because a terminal draws \
                   no box — and a keyboard-interactive exchange that asks for no secret is remembered by \
                   neither",
        },
    },
    Entry {
        file: "keybindings_page.rs",
        label: "keybindings-dialog.record",
        parity: Parity::Visual(
            "recording a key is the window's own — a key is pressed in a \
             window; the CLI's half is `emt keybinds export` and \
             `emt keybinds import`, which read and write the bindings in \
             a file",
        ),
    },
    Entry {
        file: "keybindings_page.rs",
        label: "keybindings-dialog.reset",
        parity: Parity::Command {
            command: &["config"],
            mentions: "set",
            note: "the reset writes the schema's **default** binding of the action \
                   into `settings.toml`, and `emt config set` writes the same \
                   file the same way",
        },
    },
    // The panel's **Kind** choice: the row's list is the schema's
    // `ssh.keygen_type` allowed values, read out of the schema, and the command's
    // `--type` takes the same three words.
    Entry {
        file: "keygen_dialog.rs",
        label: "keygen-dialog.kind",
        parity: Parity::Command {
            command: &["key", "generate"],
            mentions: "--type",
            note: "the three kinds are the schema's `ssh.keygen_type` allowed list read out \
                   of the schema — `ed25519`, `rsa-4096`, `ecdsa-p256` — and \
                   `emt key generate --type NAME` takes the same three words from the \
                   same list, refusing a fourth with the three named; without the flag the window and \
                   the command line start on the schema's own default, and the window's \
                   *Generate* button is the row below",
        },
    },
    Entry {
        file: "keygen_dialog.rs",
        label: "keygen-dialog.generate",
        parity: Parity::Command {
            command: &["key", "generate"],
            mentions: "",
            note: "the same pair of keys, over the same functions, with the same \
                   refusal to overwrite a file that is already there",
        },
    },
    Entry {
        file: "keygen_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // The status strip's **Details** panel: it shows the window's own notes again; the
    // CLI prints its messages to its own terminal.
    Entry {
        file: "status_details.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "status_details.rs",
        label: "button-copy",
        parity: Parity::Visual(
            "copying a note the window showed is the window's own; the CLI prints its messages \
             where they can be copied already",
        ),
    },
    // The results panel's **view switcher**: the three views are the command's
    // own display flags, and the row's answer names which of the three the
    // shell has.
    Entry {
        file: "parallel_dialog.rs",
        label: "parallel-dialog.mode",
        parity: Parity::Command {
            command: &["run"],
            mentions: "--unified",
            note: "the same three views, chosen **before** the run instead of switched after \
                   it: `emt run` prints the **stream** by default (`--stream` says so \
                   in words), `--unified` is the one transcript with every line prefixed \
                   `host: `, and `--json`/`--csv` are the row-per-host record the panel's \
                   *Table* shows. What the shell leaves out is the switch over a run it has \
                   already printed, and the *Table*'s row that opens one host's whole output",
        },
    },
    Entry {
        file: "parallel_dialog.rs",
        label: "button-run",
        parity: Parity::Command {
            command: &["run"],
            mentions: "",
            note: "the same run over the same hosts and the same command, with the \
                   same three views",
        },
    },
    Entry {
        file: "parallel_dialog.rs",
        label: "parallel-dialog.retry",
        parity: Parity::Visual(
            "the retry runs **the rows of that run** again, and the command \
             line's run is a run of its own — `emt run` runs the command \
             over the hosts again",
        ),
    },
    Entry {
        file: "parallel_dialog.rs",
        label: "parallel-dialog.cancel-run",
        parity: Parity::Command {
            command: &["run"],
            mentions: "",
            note: "the command line stops the run with `Ctrl+C`; the window's \
                   button stops it with the pointer, and both of them stop \
                   **every** target and leave the rows saying `cancelled`",
        },
    },
    Entry {
        file: "parallel_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "parallel_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // The **host picker's** door — the *Choose…* button that opens the
    // checklist of every saved host.
    Entry {
        file: "parallel_dialog.rs",
        label: "parallel-dialog.choose",
        parity: Parity::Visual(
            "the button opens the **checklist of the saved hosts** and fills the \
             form's **Hosts** field with the ticked ones, and the CLI's answer is \
             the same hosts named on the command line: `emt run HOSTS -- COMMAND`",
        ),
    },
    // The **host picker** — the *Run on many hosts* form's **Hosts**
    // field gets a checklist of every saved host.
    Entry {
        file: "host_picker.rs",
        label: "host-picker.select-all",
        parity: Parity::Visual(
            "the group's own button ticks every host of the folder, and the CLI's \
             answer is the **hosts named on the command line**: `emt run` \
             takes the hosts as its own arguments, and it takes no folder",
        ),
    },
    Entry {
        file: "host_picker.rs",
        label: "host-picker.select-none",
        parity: Parity::Visual(
            "the group's own button unticks every host of the folder, and the CLI's \
             answer is the **hosts named on the command line**: `emt run` \
             takes the hosts as its own arguments, and it takes no folder",
        ),
    },
    Entry {
        file: "host_picker.rs",
        label: "host-picker.use",
        parity: Parity::Visual(
            "the ticked hosts fill the form's **Hosts** field, and the CLI's answer \
             is the same run over the same hosts: `emt run HOSTS -- COMMAND`",
        ),
    },
    Entry {
        file: "host_picker.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "passphrase_dialog.rs",
        label: "button-unlock",
        parity: Parity::Visual(
            "the passphrase of a private key is asked by the connect that needs \
             the key, and the command line asks it in its own terminal \
             (`emt ssh`)",
        ),
    },
    Entry {
        file: "passphrase_dialog.rs",
        label: "passphrase-dialog.remember",
        parity: Parity::Visual(
            "the decision to keep a passphrase is the window's own; the CLI \
             keeps a **password** in the store (`emt secret set`), not a \
             key's passphrase",
        ),
    },
    Entry {
        file: "passphrase_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "password_dialog.rs",
        label: "button-connect",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the same session: the panel asks for the password in the window, \
                   and `emt ssh HOST` asks for it in the terminal",
        },
    },
    Entry {
        file: "password_dialog.rs",
        label: "password-dialog.remember",
        parity: Parity::Command {
            command: &["secret", "set"],
            mentions: "",
            note: "the decision to keep the password is the same one `emt secret \
                   set` makes — and the value is read from the terminal, never from \
                   `argv`. What happens to it is then one report in the core \
                   (`PasswordSaveReport`), said by the window and the command line: the window's status \
                   strip and notice (`app/notes.rs`'s `say_password_reports`) and the \
                   command line's standard error (`emuterra-cli`'s `say_password_reports`) \
                   — stored, kept for the session only, refused by the policy, refused by \
                   a host key confirmed now, or refused by the store itself",
        },
    },
    Entry {
        file: "password_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "crash_panel.rs",
        label: "button-copy",
        parity: Parity::Command {
            command: &["crash", "show"],
            mentions: "",
            note: "the report's whole text, printed where the panel copies it",
        },
    },
    Entry {
        file: "crash_panel.rs",
        label: "crash.folder",
        parity: Parity::Command {
            command: &["crash", "ls"],
            mentions: "",
            note: "the crash files and the folder they are in",
        },
    },
    Entry {
        file: "crash_panel.rs",
        label: "crash.draft",
        parity: Parity::Command {
            command: &["crash", "draft"],
            mentions: "",
            note: "the same draft text; nothing is sent by either",
        },
    },
    Entry {
        file: "crash_panel.rs",
        label: "crash.dismiss",
        parity: Parity::Visual("dismissing the panel is the window's own; the report stays on disk"),
    },
    // The install branch's **Key** choice: the row's three values are the flag's
    // three answers, read by the same `KeyChoice::parse` on both sides.
    Entry {
        file: "rotate_dialog.rs",
        label: "rotate-dialog.key",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "--key",
            note: "`emt key install HOST --key NAME` takes the row's three answers \
                   through the one parser (`emuterra_core::key_scope::KeyChoice::parse`): \
                   `host` is a new key for this host only, `group` is the folder's shared \
                   key, and the row's *existing key* is the file the form's path row asks \
                   for — the shell takes that path as the same flag's value; with no flag \
                   the folder's choice and then `ssh.key_scope` decide, as they do in the \
                   form. `key rotate` takes the same flag",
        },
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "rotate-dialog.install",
        parity: Parity::Command {
            command: &["key", "install"],
            mentions: "",
            note: "the same run of the same steps, over the same host",
        },
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "rotate-dialog.rotate",
        parity: Parity::Command {
            command: &["key", "rotate"],
            mentions: "",
            note: "the same five steps, and the same rule that no step can lock the \
                   person out",
        },
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "rotate-dialog.browse",
        parity: Parity::Visual(
            "*Browse…* fills the form's *Key* row from the operating system's own \
             file dialog, opened in the keys directory; the CLI's answer is the \
             **key path on the command line**: `emt key rotate HOST --key PATH`",
        ),
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "error.copy-details",
        parity: Parity::Visual(
            "the copy puts the failure sentence on the clipboard, and the clipboard              is the window's own; the command prints the same sentence on stderr",
        ),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "error.copy-details",
        parity: Parity::Visual(
            "the copy puts the failure sentence on the clipboard, and the clipboard              is the window's own; the command prints the same sentence on stderr",
        ),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-browse",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--key",
            note: "the file picker fills the path; the command takes it as `--key FILE`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-clipboard",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--line",
            note: "the clipboard's public key line; the command takes it as `--line TEXT`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-advanced",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--options",
            note: "the restrictions are the key line's options: `--options`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-restrict",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--options",
            note: "`--options restrict`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-no-pty",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--options",
            note: "`--options no-pty`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-no-forwarding",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--options",
            note: "`--options no-port-forwarding`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-no-agent",
        parity: Parity::Command {
            command: &["key", "remote", "add"],
            mentions: "--options",
            note: "`--options no-agent-forwarding,no-X11-forwarding`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-done",
        parity: Parity::Visual("closing the result of an add is the window's own"),
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "rotate_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "the same edit: `key remote add HOST KEY`, with the same re-read, backup and verify",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-button",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "the same edit, confirmed in the form",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.remove-selected",
        parity: Parity::Command {
            command: &["key","remote","remove"],
            mentions: "",
            note: "the same edit: `key remote remove HOST FINGERPRINT`, with the same lock-out refusals",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.confirm-remove",
        parity: Parity::Command {
            command: &["key","remote","remove"],
            mentions: "",
            note: "the same edit, after the confirmation the window shows",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.retry",
        parity: Parity::Command {
            command: &["key","remote","list"],
            mentions: "",
            note: "the same read: `key remote list HOST`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-preview",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "`--dry-run` reads every host of the folder and writes nothing",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-run",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "`key remote add|remove --group FOLDER` runs the previewed plan",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-back",
        parity: Parity::Visual(
            "going back a step in the folder flow is the window's own; the shell \
             previews with `--dry-run` and runs without it",
        ),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.account",
        parity: Parity::Command {
            command: &["key","remote","list"],
            mentions: "",
            note: "`key remote list HOST --user NAME` reads another account when connected as root; `add|remove --user NAME` edits it, on a host or with `--group`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-account",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "--user",
            note: "`key remote add|remove --group FOLDER --user NAME` edits that account on every host (needs root unless it is the connected account)",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.add-source",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "the key to add is a path or the pasted line on the command line",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-operation",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "`add` and `remove` are the two sub-commands, both with `--group FOLDER`",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.folder-key",
        parity: Parity::Command {
            command: &["key","remote","add"],
            mentions: "",
            note: "the key to add is a path or the pasted line on the command line",
        },
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "remote_keys_dialog.rs",
        label: "remote-keys.confirm-other-way",
        parity: Parity::Command {
            command: &["key", "remote", "remove"],
            mentions: "--allow-empty",
            note: "the box is the flag: removing the last key of the account you are connected as",
        },
    },
    Entry {
        file: "secret_dialog.rs",
        label: "secret-dialog.answer",
        parity: Parity::Command {
            command: &["askpass"],
            mentions: "",
            note: "the CLI's half is `SSH_ASKPASS=emt`: the question comes from \
                   the program and the answer goes back to it — and the panel is the \
                   **only** place a secret is typed",
        },
    },
    Entry {
        file: "secret_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // ── the sudo password panel ────────────────
    Entry {
        file: "sudo_dialog.rs",
        label: "sudo-dialog.answer",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "--sudo",
            note: "the CLI asks the same question on the terminal with the echo off and sends \
                   the answer once to `sudo -S`",
        },
    },
    Entry {
        file: "sudo_dialog.rs",
        label: "sudo-dialog.remember",
        parity: Parity::Visual(
            "the CLI never stores the sudo password: *Remember* is the window's choice and \
             `emt sftp --sudo` asks on every run",
        ),
    },
    Entry {
        file: "sudo_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // ── the Settings **page** ──────────────────────────
    //
    // The page replaced the panel, and its rows replaced the panel's: a row that
    // describes a thing the CLI cannot do is a lie in the table, and a row that
    // describes what the CLI **does** have is the point of the table.
    //
    // **The commit.** OK writes the page's pending values in **one** batch —
    // `Settings::update_many`, one lock and one write, the same file the CLI
    // writes. `emt config set` writes one key per call: the same rules, one
    // key or many.
    Entry {
        file: "settings_page.rs",
        label: "button-ok",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "OK writes every pending row in **one** batch — one lock, one \
                   read, one write — through the same writer `emt config set` \
                   uses; the command writes one key per call, the same rules one \
                   key or many, and the page's OK is the classic sheet's *commit \
                   and close*",
        },
    },
    // **Apply** is the same batch, and the page stays open.
    Entry {
        file: "settings_page.rs",
        label: "button-apply",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "Apply is the same batch as OK and the page stays open; the \
                   command's one key per call applies one value the same way",
        },
    },
    Entry {
        file: "settings_page.rs",
        label: "button-cancel",
        parity: Parity::Visual(
            "dropping the pending values writes nothing, and the shell has no transaction to drop",
        ),
    },
    // **The search** is a way of **finding** a key: `emt config list`
    // prints every key of the same schema, so the two are one schema read two
    // ways.
    Entry {
        file: "settings_page.rs",
        label: "settings-page.search-placeholder",
        parity: Parity::Command {
            command: &["config", "list"],
            mentions: "",
            note: "the search finds a key by its name, its description or its own \
                   key; `emt config list` prints every key of the same schema, \
                   so the two are the same table read two ways",
        },
    },
    // **A row's Reset** writes the schema's default back through the same
    // writer: `emt config set <key> <default>` writes the same value.
    Entry {
        file: "settings_page.rs",
        label: "settings-page.reset",
        parity: Parity::Command {
            command: &["config", "set"],
            mentions: "",
            note: "Reset writes the schema's own default for one key through the \
                   same locked writer; `emt config set <key> <default>` is \
                   that write from the shell, and the default is the schema's in \
                   both",
        },
    },
    // **The About category** draws the build's facts: the version, the files and
    // the notices. `emt version` is the same version.
    Entry {
        file: "settings_page.rs",
        label: "help.about-title",
        parity: Parity::Command {
            command: &["version"],
            mentions: "",
            note: "the About category draws the build's facts — the version, the \
                   files this window reads and the notices; `emt version` (and \
                   `--version`) prints the same version and build, and \
                   `emt config list` prints the files' keys",
        },
    },
    Entry {
        file: "shell_integration_dialog.rs",
        label: "shell-integration.copy",
        parity: Parity::Command {
            command: &["shell-integration"],
            mentions: "print",
            note: "the snippet is the same one `emt shell-integration print` \
                   prints",
        },
    },
    Entry {
        file: "shell_integration_dialog.rs",
        label: "shell-integration.install",
        parity: Parity::Command {
            command: &["shell-integration"],
            mentions: "install",
            note: "the same block, written into the same rc file — and a **remote** \
                   host is never written to",
        },
    },
    Entry {
        file: "shell_integration_dialog.rs",
        label: "shell-integration.uninstall",
        parity: Parity::Command {
            command: &["shell-integration"],
            mentions: "uninstall",
            note: "the same block, taken out of the same rc file",
        },
    },
    Entry {
        file: "shell_integration_dialog.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "sync_dialog.rs",
        label: "sync-panel.compare",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "--dry-run",
            note: "the plan is the dry run: `emt sync SRC DST --dry-run` prints \
                   what would be copied and what would be removed",
        },
    },
    Entry {
        file: "sync_dialog.rs",
        label: "sync-panel.run",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "",
            note: "the same copy, with the same plan and the same rule that nothing \
                   is removed without being asked for",
        },
    },
    Entry {
        file: "sync_dialog.rs",
        label: "sync-panel.compare-text",
        parity: Parity::Command {
            command: &["diff"],
            mentions: "--text",
            note: "the same comparison of two files as text",
        },
    },
    Entry {
        file: "sync_dialog.rs",
        label: "sync-panel.delete-extras",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "--delete",
            note: "the same removal of the files that are only on the destination",
        },
    },
    Entry {
        file: "sync_dialog.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // The editor's **Section** choice: the three sections are the pop-up's own
    // layout.
    Entry {
        file: "syntax_editor.rs",
        label: "syntax-editor.section",
        parity: Parity::Visual(
            "which of the pop-up's three sections is on screen is the window's own layout, \
             and the section names nothing the shell has to choose: the definition the \
             sections describe is one `.msyn` file, read and written whole by `emt \
             syntax ls|import|export`",
        ),
    },
    Entry {
        file: "syntax_editor.rs",
        label: "syntax-editor.fill-with-samples",
        parity: Parity::Visual("filling the editor with samples is the editor's own"),
    },
    Entry {
        file: "syntax_editor.rs",
        label: "button-import",
        parity: Parity::Command {
            command: &["syntax"],
            mentions: "import",
            note: "the same file, imported into the same user slot",
        },
    },
    Entry {
        file: "syntax_editor.rs",
        label: "button-export",
        parity: Parity::Command {
            command: &["syntax"],
            mentions: "export",
            note: "the same definition, exported to the same `.msyn` shape",
        },
    },
    Entry {
        file: "syntax_editor.rs",
        label: "button-save",
        parity: Parity::Visual(
            "the save writes the definition in the editor into the user's own \
             slot; the command that writes a slot is `emt syntax import`",
        ),
    },
    Entry {
        file: "syntax_editor.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "syntax_editor.rs",
        label: "syntax-editor.regular-expressions",
        parity: Parity::Visual(
            "the editor's own option — whether the matchers are regular \
             expressions",
        ),
    },
    Entry {
        file: "syntax_editor.rs",
        label: "syntax-editor.case-sensitive",
        parity: Parity::Visual(
            "the editor's own option — whether the matchers care about the case",
        ),
    },
    Entry {
        file: "onboarding.rs",
        label: "Import or add host…",
        parity: Parity::Command {
            command: &["import"],
            mentions: "",
            note: "the host manager's import source choices and add-host form",
        },
    },
    Entry {
        file: "onboarding.rs",
        label: "Connect…",
        parity: Parity::Command {
            command: &["ssh"],
            mentions: "",
            note: "the command-line connection path",
        },
    },
    Entry {
        file: "onboarding.rs",
        label: "Open SFTP",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "",
            note: "the command-line SFTP browser",
        },
    },
    Entry {
        file: "onboarding.rs",
        label: "Done",
        parity: Parity::Visual("per-window first-run progress is a Home strip action"),
    },
    Entry {
        file: "onboarding.rs",
        label: "Skip",
        parity: Parity::Visual("per-window first-run progress is a Home strip action"),
    },
    Entry {
        file: "onboarding.rs",
        label: "Do not show again",
        parity: Parity::Visual("the Home guide's visibility is window presentation state"),
    },
    // ── the **Files page** ───────────────────────────────────────
    //
    // The page is a **tab** and not the panel it replaced, and its controls
    // are drawn by `chrome.rs` out of the model's facts — so the table reads
    // them **there**. The panel's own rows went with the panel.
    //
    // The page's **toolbar** — the pane's own buttons, between the two panes.
    Entry {
        file: "chrome.rs",
        label: "context.up",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "cd",
            note: "the parent folder — `emt sftp HOST cd ..` walks the same \
                   path up over the same connection",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "context.refresh",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "ls",
            note: "the same listing read again — `emt sftp HOST ls` reads it \
                   and the button reads it once more",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "context.download",
        parity: Parity::Command {
            command: &["get"],
            mentions: "",
            note: "the same files fetched by the same engine, over the same \
                   verification — `emt get HOST:REMOTE LOCAL`. The **window** \
                   asks with the **operating system's** Save dialog where the file \
                   goes; the command's answer is the path on the command line",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "context.upload",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the same files sent by the same engine — `emt put LOCAL... \
                   HOST:REMOTE`. The **window** asks with the **operating system's** \
                   Open dialog which files to send; the command's answer is the list \
                   of paths on the command line",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "context.upload-folder",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the same folder sent as a tree by the same engine — `emt put \
                   LOCAL_FOLDER HOST:REMOTE`. The **window** asks with the \
                   **operating system's** directory dialog which folder to send",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "context.new-folder",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mkdir",
            note: "the same folder made over the same connection — `emt sftp \
                   HOST mkdir NAME`",
        },
    },
    // The toolbar's **Rename** button: the page's own rename — the panel the
    // SFTP side panel's row menu opens, asked for the entry under the cursor
    // in the pane the keyboard is in.
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.rename-entry",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mv",
            note: "the same rename of the same file over the same connection — \
                   `emt sftp HOST mv OLD NEW`. The **local** pane renames on \
                   this machine, with the same name rules; the command line's half \
                   is the server's `mv`",
        },
    },
    // The **transfers** the page's toolbar offers.
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.copy",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the queue's own copy is a file that moves; the CLI moves the same \
                   files with `emt put` and `emt get`, over the same engine \
                   and with the same verification",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.move",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mv",
            note: "the same move of the same file over the same connection",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.sync",
        parity: Parity::Command {
            command: &["sync"],
            mentions: "",
            note: "the same comparison and the same plan — the page calls \
                   `emuterra-core`'s `sync` module, which `emt sync` calls \
                   too; *Delete extras* is the command's `--delete`, and nothing \
                   is removed without it",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "files-command.compare",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "",
            note: "the same classification by name, size and modified time — the page \
                   calls `emuterra-transfer`'s `compare_listings`, which \
                   `emt sftp HOST compare LOCAL REMOTE` calls too and prints the \
                   same only-left, only-right, newer and different words",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.properties",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "stat",
            note: "the same facts about the same entry — `emt sftp HOST stat \
                   PATH`",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.permissions",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "chmod",
            note: "the same mode, set over the same connection",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.edit",
        parity: Parity::Visual(
            "the edit of the entry under the cursor is the **window's** own — \
             it edits the copy in the window's editor; the CLI's half is \
             `emt edit`, which fetches the file, opens it and uploads \
             every save back",
        ),
    },
    // The **Files page**'s own *Delete*: without it the page has
        // no way to remove an entry at all.
    Entry {
        file: "chrome.rs",
        label: "context.delete",
        parity: Parity::Command {
            command: &["sftp", "rm"],
            mentions: "",
            note: "the page removes the entry under the cursor — on the server \
                   `emt sftp HOST rm PATH`, and a folder with everything in it \
                   `emt sftp HOST rm -r --yes PATH` (the same walk and the same \
                   per-entry report), and on this machine the shell's own `rm`; the \
                   panel asks first, and the command line asks for `--yes`",
        },
    },
    // The **queue's own buttons** — the ones that act on the **chosen** row.
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.pause",
        parity: Parity::Command {
            command: &["transfer", "pause"],
            mentions: "",
            note: "the same journal — the command marks the task and the queue reads \
                   the mark; the transfer that is **running** in the window is \
                   stopped by the window",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.resume",
        parity: Parity::Command {
            command: &["transfer", "resume"],
            mentions: "",
            note: "the same journal and the same rule — the chunks that are done stay \
                   done",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.cancel-selected",
        parity: Parity::Command {
            command: &["transfer", "cancel"],
            mentions: "",
            note: "the queue's own *Cancel* stops **the chosen row** — the same \
                   journal the command marks, and the destination is left exactly \
                   as it was. (It was the panel's *Cancel* before the panel went, \
                   and cancelling a panel is the window's own.)",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.cancel-all",
        parity: Parity::Command {
            command: &["transfer", "cancel"],
            mentions: "",
            note: "the same journal; the part file of a transfer that was running is \
                   thrown away and the destination is left exactly as it was. The \
                   command's answer is `--all`",
        },
    },
    // The **answers** a row's question offers.
    //
    // The window asks **in the row**, and the global key `sftp.copy_mode` is
    // the **default** and not a lock: a person who answered one row has not
    // answered the next one.
    //
    // **The CLI has no flag for these** — measured: `emt put` and
    // `emt get` carry no `--overwrite`, no `--skip` and no `--rename`,
    // and the engine replaces the destination without asking. The rows below
    // say what the CLI really does.
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.overwrite",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the same replace of the same destination — but the window \
                   **asks** first, and the answer is **the row's own**; the \
                   command replaces the destination and asks nothing, because a \
                   command line has no row to answer in",
        },
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.skip",
        parity: Parity::Visual(
            "the CLI has **no** way to leave the destination alone: `emt put` \
             replaces it and asks nothing, and there is no flag that says *do not \
             touch what is there*. The window's *Skip* answers a question the \
             command line never asks",
        ),
    },
    Entry {
        file: "chrome.rs",
        label: "transfer-queue.rename",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the CLI's answer to *write it under another name* is **the path \
                   on the command line** — `emt put LOCAL HOST:REMOTE/other-name` \
                   — and the window's answer is the row's own *Rename*, which writes \
                   beside the destination under a name the program makes",
        },
    },
    // The **picker**: the operating system's own dialog.
    Entry {
        file: "file_dialog.rs",
        label: "sftp-picker.asking-save",
        parity: Parity::Visual(
            "the download's *where does this file go* is the **operating system's \
             own** dialog — Windows' `IFileSaveDialog`, and on a desktop a \
             helper's panel — and the CLI's answer is a **path on the command \
             line**: `emt get HOST:REMOTE LOCAL` says where the file goes, \
             and a command line has no window to ask in",
        ),
    },
    Entry {
        file: "file_dialog.rs",
        label: "sftp-picker.asking-open",
        parity: Parity::Visual(
            "the upload's *which files to send* is the **operating system's own** \
             dialog, and the CLI's answer is the **list of paths on the command \
             line**: `emt put LOCAL... HOST:REMOTE`",
        ),
    },
    Entry {
        file: "update_panel.rs",
        label: "update.install",
        parity: Parity::Command {
            command: &["update"],
            mentions: "install",
            note: "the same updater, the same server and the same staging — the \
                   window asks before it installs and the command stages what the \
                   server offers",
        },
    },
    Entry {
        file: "update_panel.rs",
        label: "update.confirm-button",
        parity: Parity::Command {
            command: &["update"],
            mentions: "install",
            note: "the same confirmation — the window asks before it installs, and \
                   the command refuses to install while the binary carries the \
                   published test key",
        },
    },
    Entry {
        file: "update_panel.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "update_panel.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "diff_view.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "drop_upload.rs",
        label: "drop.folder.upload",
        parity: Parity::Visual(
            "the file that was dropped is uploaded by the **window**; the CLI's \
             half is `emt put`",
        ),
    },
    Entry {
        file: "drop_upload.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    // The form's **Kind** choice: the three forwards the row offers are the
    // command's three switches, and the stored kind is printed back with the
    // row's own word.
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.kind",
        parity: Parity::Command {
            command: &["tunnel", "add"],
            mentions: "-L",
            note: "`local`, `remote` and `dynamic` are `-L`, `-R` and `-D`: \
                   `emt tunnel add --name NAME -L SPEC HOST` stores a local forward, \
                   `-R` a remote one and `-D` a SOCKS5 proxy, exactly one of the three is \
                   needed and a specification alone is refused; `tunnel ls` prints the \
                   stored kind back as the same three words. What the shell leaves out is \
                   the form's free-port picker (`emt tunnel status` answers whether \
                   the port it was given is free)",
        },
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.add",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "add",
            note: "the same tunnel, stored in the same file — `emt tunnel add` \
                   writes `tunnels.toml` in the shape the form writes",
        },
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.save",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "rm",
            note: "*Save* of an edited tunnel replaces its entry of `tunnels.toml`; the \
                   command line does it as `emt tunnel rm NAME` and then \
                   `emt tunnel add` (`add` never overwrites)",
        },
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.delete",
        parity: Parity::Command {
            command: &["tunnel", "rm"],
            mentions: "",
            note: "the same entry of the same file: `emt tunnel rm NAME` removes it",
        },
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.restart",
        parity: Parity::Visual(
            "restarting the running tunnel the window owns is the window's own: a \
             foreground `emt tunnel start` is a process of its own",
        ),
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.expose-confirm",
        parity: Parity::Command {
            command: &["tunnel"],
            mentions: "--expose",
            note: "the same question and the same rule: a bind outside the loopback \
                   is exposed only when the flag says so",
        },
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.change-port",
        parity: Parity::Visual(
            "the port of a tunnel that cannot start is the **window's** own; \
             the command's half is `emt tunnel add -L SPEC HOST`",
        ),
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.pick-free",
        parity: Parity::Visual(
            "the free port the form picks is the window's own; the command's \
             half is the same rule in `emt tunnel status`",
        ),
    },
    Entry {
        file: "tunnel_form.rs",
        label: "tunnel-form.cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "app.rs",
        label: "button-copy",
        parity: Parity::Visual(
            "the window asks before it copies a lot of text; the copy itself is \
             a **pane's** own, and the CLI has no pane",
        ),
    },
    // The **session property sheet**'s own foot: the sheet's three buttons
    // are the window's half of the bookmark's writer, and the shell's half
    // is `emt bookmark edit` — the same file, the same store and the
    // same refusals.
    Entry {
        file: "app.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["bookmark", "edit"],
            mentions: "--port",
            note: "the sheet's Save writes the fields that changed and closes the sheet; \
                   `emt bookmark edit` writes the same fields and stays. The alias \
                   is the one field the sheet writes with `bookmark rename`",
        },
    },
    Entry {
        file: "app.rs",
        label: "button-cancel",
        parity: Parity::Visual(
            "the sheet's Cancel drops what was typed and writes nothing; there is no \
             command for a thing that was not written",
        ),
    },
    Entry {
        file: "app.rs",
        label: "button-import",
        parity: Parity::Command {
            command: &["import"],
            mentions: "",
            note: "the sheet's Import for a host that lives only in the ssh config opens \
                   the same checklist the host manager's Import… opens, with that host \
                   ticked; `emt import` writes the hosts that were ticked",
        },
    },
    Entry {
        file: "app.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "app.rs",
        label: "button-close",
        parity: Parity::Visual("closing a panel is the window's own"),
    },
    Entry {
        file: "app.rs",
        label: "button-quit",
        parity: Parity::Visual("quitting the program from its window is the window's own"),
    },
    Entry {
        file: "app.rs",
        label: "edit.ask.open",
        parity: Parity::Visual(
            "a program asked for a file and the window opens it in its \
             **editor**; the CLI's half is `emt sftp`, which opens the \
             same file over SFTP",
        ),
    },
    Entry {
        file: "app.rs",
        label: "edit.ask.download",
        parity: Parity::Command {
            command: &["get"],
            mentions: "",
            note: "the same file, downloaded with the same verification",
        },
    },
    Entry {
        file: "app.rs",
        label: "edit.conflict.overwrite",
        parity: Parity::Visual(
            "the file on the **server** changed and the answer is a person's; \
             the CLI's half is `emt put`, which replaces the file only \
             after the bytes are there",
        ),
    },
    Entry {
        file: "app.rs",
        label: "edit.conflict.save-as",
        parity: Parity::Visual(
            "the same conflict, and the copy is written under another name — \
             the window's own; `emt put` names the destination on the \
             command line",
        ),
    },
    Entry {
        file: "app.rs",
        label: "edit.conflict.discard",
        parity: Parity::Visual(
            "the same conflict, and the local copy is dropped — the window's \
             own",
        ),
    },
    Entry {
        file: "app.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["macro", "import"],
            mentions: "force",
            note: "the rename panel's Save writes the macro under the new name through the \
                   store; the command line writes a macro file with `emt macro import \
                   FILE --force` and removes the old one with `emt macro rm`",
        },
    },
    Entry {
        file: "app.rs",
        label: "macro-export.export",
        parity: Parity::Command {
            command: &["macro", "export"],
            mentions: "",
            note: "the panel's file field is `emt macro export NAME FILE`'s FILE",
        },
    },
    Entry {
        file: "macro_steps.rs",
        label: "button-save",
        parity: Parity::Command {
            command: &["macro", "import"],
            mentions: "force",
            note: "the editor's Save writes the steps through the store; the command line \
                   writes a macro file with `emt macro import FILE --force`",
        },
    },
    Entry {
        file: "macro_steps.rs",
        label: "button-cancel",
        parity: Parity::Visual("cancelling a panel is the window's own"),
    },
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.up",
        parity: Parity::Visual(
            "reordering the steps is the editor's own: the command line edits the macro's \
             file in a text editor and imports it",
        ),
    },
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.down",
        parity: Parity::Visual(
            "reordering the steps is the editor's own: the command line edits the macro's \
             file in a text editor and imports it",
        ),
    },
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.delete",
        parity: Parity::Visual(
            "deleting a step is the editor's own: the command line edits the macro's file \
             in a text editor and imports it (`emt macro rm` removes a whole macro)",
        ),
    },
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.add-step",
        parity: Parity::Visual(
            "adding a step is the editor's own: the menu's seven kinds append a step the \
             command line writes in the macro's file and imports (`emt macro import \
             FILE --force`)",        ),
    },
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.record-key",
        parity: Parity::Visual(
            "adding a step is the editor's own: the command line edits the macro's file in a \
             text editor and imports it",
        ),
    },
    // The **Key** picker is the same class as the step rows above, and its answer
    // says what the value **is**: the row's whole vocabulary is the `keys` step's
    // escaped `bytes`, the one text the macro file holds and the one text
    // `escape_bytes` writes — so the file the shell imports already carries the
    // key the picker offers.
    Entry {
        file: "macro_steps.rs",
        label: "macro-steps.key-picker",
        parity: Parity::Visual(
            "choosing the key a step types is the editor's own: the row's value is the \
             `keys` step's escaped `bytes` — the same text `emuterra_session::macros::\
             escape_bytes` writes into the file and `emt macro show` prints back — and \
             the command line edits that file and imports it (`emt macro import FILE \
             --force`, `macro export` writes it out again)",
        ),
    },
    Entry {
        file: "app.rs",
        label: "session-sheet.import-to-edit",
        parity: Parity::Visual(
            "importing a host that lives only in the ssh config opens the import checklist \
             with that host ticked; the command line writes a bookmark with \
             `emt bookmark add`",
        ),
    },
    Entry {
        file: "app.rs",
        label: "macro-dialog.record",
        parity: Parity::Visual(
            "recording a macro is the window's own — a macro is recorded from \
             the keyboard and the mouse of a window",
        ),
    },
    // The **SFTP side tab**'s menu. The browser reuses the transfer engine
    // and the SFTP worker the CLI already has; the two rows that are the
    // window's own are the clipboard and the navigation, because neither is a
    // file operation.
    Entry {
        file: "context_menu.rs",
        label: "Open",
        parity: Parity::Command {
            command: &["edit"],
            mentions: "",
            note: "the side tab opens the file through the edit worker; `emt \
                   edit HOST:PATH` fetches the same copy and opens it in the editor, \
                   and `emt get` fetches one the editor cannot take",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Download…",
        parity: Parity::Command {
            command: &["get"],
            mentions: "",
            note: "the menu asks where the selection goes with the operating \
                   system's own Save dialog and queues it through the transfer \
                   queue; `emt get` moves the same files and folders with the \
                   same engine and the same verification",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Upload…",
        parity: Parity::Command {
            command: &["put"],
            mentions: "",
            note: "the menu asks which files to send with the operating system's \
                   own Open dialog and queues them into the folder the browser \
                   shows; `emt put` uploads the same paths with the atomic \
                   replace the queue uses",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "New folder…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mkdir",
            note: "the panel asks for a name and the worker makes the folder; \
                   `emt sftp HOST mkdir PATH` makes the same one",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Rename…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "mv",
            note: "the panel refuses a target that exists and the worker moves the \
                   entry; `emt sftp HOST mv OLD NEW` moves the same one",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Delete…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "rm",
            note: "the panel names how many entries go and the worker removes \
                   them; `emt sftp HOST rm PATH` removes the same ones (and \
                   `rmdir` for a folder)",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Permissions…",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "chmod",
            note: "the panel edits the low twelve permission bits; `emt sftp \
                   HOST chmod MODE PATH` writes the same mode",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Properties",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "stat",
            note: "the panel asks the worker for the attributes of one entry; \
                   `emt sftp HOST stat PATH` asks for the same ones",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Copy path",
        parity: Parity::Visual(
            "the clipboard is the window's; the CLI prints a path and the shell \
             copies it",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Go to…",
        parity: Parity::Visual(
            "navigating the browser is the window's own; every CLI command takes \
             the path it acts on, and the REPL's `cd` changes its own directory",
        ),
    },
    Entry {
        file: "context_menu.rs",
        label: "Refresh",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "ls",
            note: "the browser asks the worker for the listing again; `emt \
                   sftp HOST ls` lists the same directory once",
        },
    },
    Entry {
        file: "context_menu.rs",
        label: "Up",
        parity: Parity::Command {
            command: &["sftp"],
            mentions: "cd",
            note: "the browser opens the parent folder; the REPL's `cd ..` changes \
                   the directory it lists, and every other command takes its path",
        },
    },
];

/// The window's own file, read from the source tree.
///
/// **Read once**. The split module trees (`app/`, `chrome/`) are read
/// **whole** and joined, and the parity table names the same file again and
/// again — the table has a row per menu row and per panel button, and every
/// row asks for its file. Reading and joining the tree once per row made the
/// parity tests the slowest tests of the target; the file does not change
/// while the tests run, so it is read **once** and kept.
fn gui_source(file: &str) -> String {
    static CACHE: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, &'static str>>,
    > = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(text) = cache.get(file) {
        return (*text).to_string();
    }
    let text: &'static str = Box::leak(gui_source_uncached(file).into_boxed_str());
    cache.insert(file.to_string(), text);
    text.to_string()
}

/// The window's own file, read from the source tree — the read itself.
fn gui_source_uncached(file: &str) -> String {
    let root = ui_source_dir();
    let split_dir = match file {
        "app.rs" => Some("app"),
        "chrome.rs" => Some("chrome"),
        _ => None,
    };
    if let Some(directory) = split_dir {
        let path = root.join(directory);
        let mut files = Vec::new();
        collect_rust_sources(&path, &mut files);
        files.sort();
        assert!(
            !files.is_empty(),
            "{} has to contain readable Rust source files",
            path.display()
        );
        return files
            .into_iter()
            .map(|file| {
                std::fs::read_to_string(&file)
                    .unwrap_or_else(|e| panic!("{} has to be readable: {e}", file.display()))
            })
            .collect::<Vec<_>>()
            .join("\n");
    }

    let path = root.join(file);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} has to be readable: {e}", path.display()))
}

/// Collects every Rust source file under a split GUI module directory.
fn collect_rust_sources(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    let entries = std::fs::read_dir(directory)
        .unwrap_or_else(|e| panic!("{} has to be readable: {e}", directory.display()));
    for entry in entries {
        let entry = entry
            .unwrap_or_else(|e| panic!("{} has an unreadable entry: {e}", directory.display()));
        let path = entry.path();
        if path.is_dir() {
            collect_rust_sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The window's source directory — the files the window itself compiles.
fn ui_source_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../emuterra-ui/src")
}

/// The **English catalogue** the window's rows name their text in.
///
/// A menu row's table holds the row's catalogue **key** and not its sentence:
/// the sentence lives in `assets/i18n/en.ftl`, so this is where a scraper finds
/// the English label the parity table names. It is the same file the window
/// carries (`emuterra_session::i18n::builtin_text("en")`) and the tests here
/// read it from disk on purpose: the *source* is what the table is checked
/// against, and a stale copy would not be the thing a translator edits.
fn english_catalogue() -> &'static std::collections::BTreeMap<String, String> {
    static CATALOGUE: std::sync::LazyLock<std::collections::BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| {
            let path =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/i18n/en.ftl");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{} has to be readable: {e}", path.display()));
            let (catalogue, problems) = emuterra_session::i18n::Catalogue::parse(&text);
            assert!(
                problems.is_empty(),
                "{} has lines the reader cannot use: {problems:?}",
                path.display()
            );
            catalogue
                .keys()
                .map(|key| {
                    (
                        key.to_string(),
                        catalogue.get(key).unwrap_or_default().to_string(),
                    )
                })
                .collect()
        });
    &CATALOGUE
}

/// The **English label** a row's catalogue key names.
///
/// The parity table keeps naming the rows in English. A key the catalogue does
/// not have is a bug the scanner also reports; here it fails loudly with the
/// key, because a silent fallback would let the table keep a label nobody
/// draws.
fn english_row_label(key: &str) -> String {
    english_catalogue().get(key).cloned().unwrap_or_else(|| {
        panic!(
            "the row key `{key}` is not in `assets/i18n/en.ftl`; a row whose key names \
                 nothing would draw its own name"
        )
    })
}

/// The arguments of the call whose `(` is at `open`, split at the commas that
/// are **not** inside a string or a bracket.
///
/// The strings matter: a label may hold a comma, and a `format!` may hold a
/// brace — and a splitter that does not know about either cuts a call in the
/// wrong place.
fn call_arguments(source: &str, open: usize) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut parts: Vec<&str> = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = open + 1;
    let mut i = open;
    while i < bytes.len() {
        let c = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_string = false;
            }
        } else {
            match c {
                b'"' => in_string = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        parts.push(&source[start..i]);
                        return parts;
                    }
                }
                b',' if depth == 1 => {
                    parts.push(&source[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    parts
}

/// The string literals of a piece of source, in order.
fn literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            let mut escaped = false;
            while j < bytes.len() {
                if escaped {
                    escaped = false;
                } else if bytes[j] == b'\\' {
                    escaped = true;
                } else if bytes[j] == b'"' {
                    break;
                }
                j += 1;
            }
            out.push(text[start..j].to_string());
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// Every call of `needle` in the source, with its arguments.
fn calls<'a>(source: &'a str, needle: &str) -> Vec<Vec<&'a str>> {
    let mut found = Vec::new();
    let mut at = 0usize;
    while let Some(offset) = source[at..].find(needle) {
        let open = at + offset + needle.len() - 1;
        found.push(call_arguments(source, open));
        at = open + 1;
    }
    found
}

/// The **built** menu rows of `menu_bar.rs`: the label and whether the row is
/// built at all.
///
/// The table holds the row's **catalogue key**; the English label the parity
/// table names is that key's text in `assets/i18n/en.ftl` — the catalogue's
/// one home. The scraper reads the key from the constructor's first argument
/// and resolves it through [`english_row_label`].
fn menu_rows(source: &str) -> Vec<(String, bool)> {
    let mut rows = Vec::new();
    for needle in ["MenuBarEntry::plain(", "MenuBarEntry::keyed("] {
        for arguments in calls(source, needle) {
            let Some(key) = arguments.first().and_then(|a| literals(a).first().cloned()) else {
                continue;
            };
            let action = arguments.get(1).copied().unwrap_or("");
            rows.push((
                english_row_label(&key),
                !action.contains("ChromeAction::NotBuilt"),
            ));
        }
    }
    rows
}

/// The catalogue keys of the actions an **empty-state sentence** offers that `app.rs` itself
/// writes (`tr!("empty-states.action.…")`).
fn empty_action_labels(source: &str) -> Vec<String> {
    const OPEN: &str = "tr!(\"empty-states.action.";
    source
        .match_indices(OPEN)
        .filter_map(|(at, _)| {
            let rest = &source[at + "tr!(\"".len()..];
            rest.find('"').map(|end| rest[..end].to_string())
        })
        .collect()
}

/// The **labels** of a panel: its buttons and its choices.
fn panel_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for arguments in calls(source, "ModalButton::new(") {
        // The first argument is the button's **key**; the rest is its label,
        // and the label may be an `if` with two of them.
        for argument in arguments.iter().skip(1) {
            labels.extend(label_literals(source, argument));
        }
    }
    for arguments in calls(source, "ModalRow::Choice {") {
        for argument in &arguments {
            if let Some(label) = argument
                .trim_start()
                .strip_prefix("label:")
                .and_then(|rest| literals(rest).first().cloned())
            {
                labels.push(label);
            }
        }
    }
    // The **choices** the file builds as a `ModalRow::Select` and writes its own
    // words on. Reading them here is what makes
    // `every_row_of_the_parity_table_names_a_gui_action_that_exists` a check on a
    // choice's row and not only on a button's: the row kind the button walk cannot
    // see has to be named by **both** readers, or the table's answer for it is a
    // claim nothing measures. A row that **borrows** its words, or that names a
    // property-sheet field, is not this panel's — [`select_rows`] says whose.
    for row in select_rows(source) {
        if let SelectLabel::Written(label) = row {
            labels.push(label);
        }
    }
    labels
}

/// What one `ModalRow::Select` construction says about its own label.
///
/// A `Select` is the row kind a **fixed choice** became when the popup audit's
/// **C4** ruled that *"type one of A, B, C"* is a choice and not a field a
/// person can spell wrong. It carries a label the way a button does, and the
/// button walk reads neither of its shapes.
enum SelectLabel {
    /// The catalogue's key, written **at the row**: `label: tr!("…")`,
    /// `&tr!(…)`, or a literal. This is what the table names a row by.
    Written(String),
    /// The row names a **property-sheet field** as its key and carries that
    /// field's label: `session_sheet.rs`'s list is where the catalogue key is
    /// written, so the guard asks the table about the field's own label, under
    /// that file. This is the sheet's *Startup macro* row.
    SheetField(String),
    /// The label is a value the builder holds — `field.label.clone()`,
    /// `label.to_string()` — so the construction names no row of its own. The
    /// guard records these by file and words and checks the rows the builder
    /// can draw somewhere else; a new one turns it red.
    Borrowed(String),
}

/// The **`Select` rows** a window file builds.
///
/// A **pattern** (`ModalRow::Select { label, .. }`) reads a row and does not
/// build one, and it has no `label:` argument — requiring the field's colon is
/// what keeps the painter's, the hit map's, the a11y tree's and the key
/// handler's matches out of this list. `modal.rs`'s own `ModalRow::select`
/// body does appear here: it builds the variant it defines, and the guard names
/// that file as the vocabulary rather than a panel.
fn select_rows(source: &str) -> Vec<SelectLabel> {
    let mut rows = Vec::new();
    // The row written out as a struct literal.
    for arguments in calls(source, "ModalRow::Select {") {
        let Some(label) = arguments
            .iter()
            .find_map(|a| a.trim_start().strip_prefix("label:"))
        else {
            continue;
        };
        let key = arguments
            .iter()
            .find(|a| a.trim_start().starts_with("key:"))
            .copied()
            .unwrap_or("");
        rows.push(select_label_of(source, key, label));
    }
    // The row built through the constructor that judges the default against the
    // options: `ModalRow::select(key, label, options, default)`.
    for arguments in calls(source, "ModalRow::select(") {
        let (Some(key), Some(label)) = (arguments.first(), arguments.get(1)) else {
            continue;
        };
        rows.push(select_label_of(source, key, label));
    }
    rows
}

/// What one construction says about its label, following the row's **key** to
/// the property sheet's field list when the words are not written at the row.
fn select_label_of(source: &str, key: &str, label: &str) -> SelectLabel {
    if let Some(written) = label_literals(source, label).first().cloned() {
        return SelectLabel::Written(written);
    }
    if let Some(name) = select_key_constant(key).and_then(sheet_field_label) {
        return SelectLabel::SheetField(name);
    }
    SelectLabel::Borrowed(label.trim().to_string())
}

/// The **field constant** a `Select` names as its key — `STARTUP_MACRO`,
/// `crate::session_sheet::STARTUP_MACRO`. A value the builder computes
/// (`field.key.to_string()`) names nothing, and the reader says so rather than
/// guessing at the next literal in the file.
fn select_key_constant(key: &str) -> Option<&str> {
    let text = key
        .trim()
        .trim_start_matches('&')
        .strip_prefix("key:")
        .unwrap_or(key.trim().trim_start_matches('&'))
        .trim();
    let last = text.rsplit("::").next()?;
    (!last.is_empty() && last.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then_some(last)
}

/// The **property sheet's** catalogue key for one of its field constants:
/// `STARTUP_MACRO` → `session-sheet.startup-macro`.
///
/// `app/modals/session.rs` draws the sheet's rows, and a row it builds out of a
/// `SessionField` carries the field's label and no word of its own — so the row
/// is dispositioned under the file that writes its words. This is the same list
/// the `session_sheet.rs` branch of [`built_labels`] reads.
fn sheet_field_label(name: &str) -> Option<String> {
    let source = gui_source("session_sheet.rs");
    // A field built by one of the sheet's helpers: `SessionField::combo(
    // SFTP_MODE, tr!("…"), …)`.
    for needle in [
        "SessionField::text(",
        "SessionField::checkbox(",
        "SessionField::combo(",
        "SessionField::link(",
    ] {
        for arguments in calls(&source, needle) {
            if arguments.first().and_then(|a| leading_identifier(a)) == Some(name) {
                if let Some(label) = arguments
                    .get(1)
                    .and_then(|a| label_literals(&source, a).first().cloned())
                {
                    return Some(label);
                }
            }
        }
    }
    // A field written out: `SessionField { key: STARTUP_MACRO, label: tr!("…"), … }`.
    for arguments in calls(&source, "SessionField {") {
        let Some(key) = arguments
            .first()
            .and_then(|a| a.trim_start().strip_prefix("key:"))
        else {
            continue;
        };
        if leading_identifier(key) != Some(name) {
            continue;
        }
        if let Some(label) = arguments
            .iter()
            .find_map(|a| a.trim_start().strip_prefix("label:"))
            .and_then(|a| label_literals(&source, a).first().cloned())
        {
            return Some(label);
        }
    }
    None
}

/// The **sheet's combo fields** — every field `app/modals/session.rs` draws as
/// a `ModalRow::Select` because its kind is `FieldKind::Combo`.
///
/// The generic arm borrows its words from whichever field it is given, so the
/// arm names no row; the sheet's list does. A fourth combo field is a fourth
/// choice the person can make, and the guard asks the table about each one.
fn sheet_combo_labels() -> Vec<String> {
    let source = gui_source("session_sheet.rs");
    calls(&source, "SessionField::combo(")
        .into_iter()
        .filter_map(|a| {
            a.get(1)
                .and_then(|label| label_literals(&source, label).first().cloned())
        })
        .collect()
}

/// The **file picker**'s two questions — the catalogue's keys.
///
/// The picker is the **operating system's** dialog and the window draws no
/// button for it, so the walk would never see it: the list is the picker's
/// **one** list of questions, and the rows that answer it say why the CLI's
/// answer is a **path on the command line**.
fn picker_labels(source: &str) -> Vec<String> {
    let Some(start) = source.find("pub const PICKER_QUESTION_KEYS") else {
        return Vec::new();
    };
    let block = &source[start..];
    let end = block.find("];").unwrap_or(block.len());
    literals(&block[..end])
}

/// The **Files page**'s controls — the catalogue's keys.
///
/// The page is drawn by `chrome.rs` out of the model's facts, and its
/// controls are three groups: the pane's own **toolbar**, the **queue's** own
/// buttons and the **answers** a row's question offers. Each group is one
/// list of catalogue keys — the tools' keys are in the enum's own `label_key`,
/// and the other two are const lists — and this reader takes all three.
///
/// The **keys** and not the drawn words: a button's word is localised, and a
/// table that named the English spelling would find nothing the moment the
/// window spoke Serbian.
fn files_page_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    // The **tools'** keys: the enum's own `label_key` writes each one once.
    if let Some(body) = fn_body(source, "pub const fn label_key(self) -> &'static str") {
        labels.extend(literals(&body));
    }
    // The **queue's** buttons and the **answers'** words: two const lists.
    for list in [
        "pub const FILES_QUEUE_BUTTON_KEYS",
        "pub const FILES_ANSWER_KEYS",
    ] {
        let Some(start) = source.find(list) else {
            continue;
        };
        let block = &source[start..];
        let end = block.find("];").unwrap_or(block.len());
        labels.extend(literals(&block[..end]));
    }
    labels
}

/// The **Help page**'s controls — the catalogue's keys.
///
/// The page is drawn by `chrome.rs` out of the model's facts, and its
/// **search field** is the one control it has of its own: the rows are facts
/// about keys and the link is the page's own text.
///
/// The **keys** and not the drawn words: a field's placeholder is localised,
/// and a table that named the English spelling would find nothing the moment
/// the window spoke Serbian.
fn help_page_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    if let Some(body) = fn_body(source, "pub fn help_page_search_placeholder()") {
        labels.extend(literals(&body));
    }
    labels
}

/// The **page's close control** — the catalogue's key.
///
/// The cross is an **icon** and not a word, so the window draws no text for
/// it — but a screen reader reads its **name**, and the name is the
/// catalogue's word for *Close*. The key lives in `chrome.rs` next to the
/// control it names, so the table reads it there.
///
/// The **key** and not the drawn words: the name is localised, and a table
/// that named the English spelling would find nothing the moment the window
/// spoke Serbian.
fn page_close_labels(source: &str) -> Vec<String> {
    let Some(body) = fn_body(source, "pub fn page_close_label()") else {
        return Vec::new();
    };
    literals(&body)
}

/// The **Diagnostics page**'s foot — the catalogue's keys.
///
/// The page is drawn by `chrome.rs` out of the model's facts, and its foot's
/// two answers are the catalogue's keys in one function — the same way the
/// Files page's controls are one list each.
///
/// The **keys** and not the drawn words: a button's word is localised, and a
/// table that named the English spelling would find nothing the moment the
/// window spoke Serbian.
fn diagnostics_page_labels(source: &str) -> Vec<String> {
    let Some(body) = fn_body(source, "pub fn diagnostics_foot_labels()") else {
        return Vec::new();
    };
    literals(&body)
}

/// The body of a function in a source file — from its opening brace to the
/// brace that closes it.
///
/// The braces are counted, so a `match` inside the body does not end it
/// early. A string with a brace in it would, and the body this reader is
/// used for holds catalogue keys — none of which has one.
fn fn_body(source: &str, signature: &str) -> Option<String> {
    let start = source.find(signature)?;
    let open = start + source[start..].find('{')?;
    let mut depth = 0usize;
    for (offset, character) in source[open..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(source[open..=open + offset].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

/// The **Settings page**'s controls: the catalogue rows its own list names.
///
/// The page has no `ModalButton::new(` — its foot is `PageButton::label()`, its
/// search field is painted out of the model, and a row's Reset is drawn only
/// while the row differs from its default. So the words are **one list** in
/// `settings_page.rs` ([`CONTROL_LABEL_KEYS`]), and the painter, the layout and
/// this reader take it. A word spelled a second time in a painter would be a
/// control this walk never saw.
fn settings_page_labels(source: &str) -> Vec<String> {
    let Some(start) = source.find("pub const CONTROL_LABEL_KEYS") else {
        return Vec::new();
    };
    let block = &source[start..];
    let end = block.find("];").unwrap_or(block.len());
    literals(&block[..end])
}

/// The **label** an argument carries — and only the label.
///
/// A `tr!` call carries the **key** and the **names of its placeholders**, and
/// the placeholders are not labels: `tr!("key-batch-dialog.running", "name" =>
/// &member.name)` draws *… — install* and not a row called `name`. So every `tr!` in
/// the argument contributes its **own** key, and an argument with no `tr!` in
/// it contributes all of its literals (a label written as an `if` has two).
fn label_literals(source: &str, argument: &str) -> Vec<String> {
    if !argument.contains("tr!(") {
        // A label written as an `if` with two of them: both are labels.
        return literals(argument);
    }
    // A `tr!` call carries the **key** and the **names of its placeholders**,
    // and the placeholders are not labels. So every `tr!` in the argument
    // contributes its **own** key — a label that is an `if` over two `tr!`
    // calls has two labels, and each of them is a row the window can draw.
    let mut keys = Vec::new();
    let mut rest = argument;
    while let Some(at) = rest.find("tr!(") {
        rest = &rest[at + "tr!(".len()..];
        if let Some(key) = leading_literal(rest) {
            keys.push(key);
        } else if let Some(name) = leading_identifier(rest) {
            if let Some(value) = const_value(source, name) {
                keys.push(value);
            }
        }
    }
    keys
}

/// The **string literal** at the start of a piece of source.
fn leading_literal(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    if !trimmed.starts_with('"') {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut j = 1usize;
    let mut escaped = false;
    while j < bytes.len() {
        if escaped {
            escaped = false;
        } else if bytes[j] == b'\\' {
            escaped = true;
        } else if bytes[j] == b'"' {
            break;
        }
        j += 1;
    }
    Some(trimmed[1..j].to_string())
}

/// The **identifier** at the start of a piece of source.
fn leading_identifier(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let end = trimmed
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(trimmed.len());
    if end == 0 {
        return None;
    }
    Some(&trimmed[..end])
}

/// The **value** of a `const` of the same file — the catalogue key it holds.
///
/// A label written as `tr!(ADD_LABEL)` names its key through a constant, and
/// the reader has to follow the name to the key: a reader that took the next
/// string literal of the file instead would report that literal as a label,
/// and the table would carry a row about a row.
fn const_value(source: &str, name: &str) -> Option<String> {
    let needle = format!("const {name}: &str = \"");
    let at = source.find(&needle)? + needle.len();
    let end = source[at..].find('"')? + at;
    Some(source[at..end].to_string())
}

/// The **rows** of a list panel — the palette's seven actions.
///
/// The list is a row of its own (`ModalRow::List`), so the panel's buttons and
/// choices do not hold the palette's rows: they are `ListItem`s, and this
/// reads them.
fn list_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for arguments in calls(source, "ListItem::new(") {
        if let Some(label) = arguments
            .first()
            .and_then(|a| label_literals(source, a).first().cloned())
        {
            labels.push(label);
        }
    }
    labels
}

/// The **rows** of the context menu — the built ones.
///
/// The menu has six tables (the pane's menu, the host's menu, the host's menu
/// without a key, the folder's two menus and the empty tree's menu), and every
/// row of every one of them is an action a person can take. A row that names
/// the phase that builds it is **not built** — the window draws it disabled —
/// and is not a parity claim, so it is not read.
fn context_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    // The **three** constructors of a row: the two that carry a **chord** and
    // the one that carries the catalogue's **words** in the key column. A
    // reader that knows only the first two cannot see the rows that print
    // *double click* and *triple click*, and a parity row that names a row the
    // reader cannot see fails for the wrong reason.
    for needle in [
        "ContextItem::with_chord(",
        "ContextItem::without_chord(",
        "ContextItem::with_hint(",
    ] {
        for arguments in calls(source, needle) {
            if let Some(key) = arguments.first().and_then(|a| literals(a).first().cloned()) {
                labels.push(english_row_label(&key));
            }
        }
    }
    labels
}

/// The **buttons** of the toolbar — the built ones.
///
/// The toolbar's table is a list of `(key, action)` pairs, and a row whose
/// action is `ChromeAction::NotBuilt` is a button the window draws disabled.
///
/// The table holds the buttons' **keys** — the identity the window keys on —
/// and the parity table names a control by the **sentence** a person reads, so
/// the key is read out of the English catalogue here.
fn toolbar_labels(source: &str) -> Vec<String> {
    let Some(start) = source.find("pub const TOOLBAR_ACTIONS") else {
        return Vec::new();
    };
    let block = &source[start..];
    let end = block.find("\n];").unwrap_or(block.len());
    let block = &block[..end];
    // Every row of the table is `("Label", ChromeAction::X)`, and the row may
    // be written over several lines — so the **literals** of the block are
    // read and each one is judged by the action that follows it.
    let literals = literals_with_positions(block);
    let mut labels = Vec::new();
    for (index, (literal, at)) in literals.iter().enumerate() {
        let next = literals
            .get(index + 1)
            .map(|(_, next_at)| *next_at)
            .unwrap_or(block.len());
        let action = &block[at + literal.len()..next];
        if action.contains("ChromeAction::") && !action.contains("NotBuilt") {
            labels.push(english_row_label(literal));
        }
    }
    labels
}

/// The string literals of a piece of source, in order, with the place each one
/// starts at.
///
/// The place matters when the reader has to say **what follows** a literal —
/// the toolbar's table is a list of tuples, and the tuple's action is what
/// says whether the button is built.
fn literals_with_positions(text: &str) -> Vec<(String, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            let mut escaped = false;
            while j < bytes.len() {
                if escaped {
                    escaped = false;
                } else if bytes[j] == b'\\' {
                    escaped = true;
                } else if bytes[j] == b'"' {
                    break;
                }
                j += 1;
            }
            out.push((text[start..j].to_string(), start));
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// The **buttons** of the first-run steps.
///
/// The steps are a table of rows, and the row's `button_key` is the
/// **catalogue's key** of the label the window draws — the words on the button
/// that opens the panel. The table names a row by the sentence a person reads,
/// so the key is read out of the English catalogue here.
fn onboarding_labels(source: &str) -> Vec<String> {
    let Some(start) = source.find("pub const ONBOARDING_STEPS") else {
        return Vec::new();
    };
    let block = &source[start..];
    let end = block.find("\n];").unwrap_or(block.len());
    let block = &block[..end];
    let mut labels = Vec::new();
    let mut rest = block;
    while let Some(at) = rest.find("button_key:") {
        rest = &rest[at + "button_key:".len()..];
        if let Some(key) = literals(rest).first().cloned() {
            labels.push(english_row_label(&key));
        }
    }
    labels.extend([
        english_row_label("onboarding.done"),
        english_row_label("onboarding.skip-step"),
        english_row_label("onboarding.do-not-show-again"),
    ]);
    labels
}

/// The **actions** of the rebindable table.
///
/// The table is `emuterra_session::keybinds::KEYBINDINGS` — the same table the
/// window's own panel draws — and the CLI depends on that crate, so it is
/// read from the crate and not from a copy of its text.
fn keybind_labels() -> Vec<String> {
    emuterra_session::keybinds::KEYBINDINGS
        .iter()
        .map(|row| row.action.to_string())
        .collect()
}

/// The labels of a window file: the menu bar's rows (the **built** ones) or
/// a panel's buttons and choices.
///
/// **Scanned once per file**: the scan walks the whole text of the file — for
/// the split module trees that is every source file of the tree, joined — and
/// the parity table asks for the same file once per row.
fn built_labels(file: &str) -> Vec<String> {
    static CACHE: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<String>>>,
    > = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(labels) = cache.get(file) {
        return labels.clone();
    }
    let labels = built_labels_uncached(file);
    cache.insert(file.to_string(), labels.clone());
    labels
}

/// The labels of a window file — the scan itself.
fn built_labels_uncached(file: &str) -> Vec<String> {
    if file == "keybinds.rs" {
        return keybind_labels();
    }
    let source = gui_source(file);
    if file == "session_sheet.rs" {
        // The sheet's visible rows that draw no button: the Basic tab's bookmark
        // tag field, the Advanced tab's **Startup macro** choice, and every
        // **combo** field the sheet lists — each of them a row
        // `app/modals/session.rs` builds as a `ModalRow::Select` out of the field
        // this list writes, so its words are the catalogue key written here and not
        // a word the painter owns.
        let mut labels: Vec<String> = literals(&source)
            .into_iter()
            .filter(|label| label == "session-sheet.tags" || label == "session-sheet.startup-macro")
            .collect();
        labels.extend(sheet_combo_labels());
        labels
    } else if file == "host_picker.rs" {
        // Group actions are text links in the heading row, so they are not
        // ModalButtons. Their catalogue keys are the visible actions.
        literals(&source)
            .into_iter()
            .filter(|label| {
                matches!(
                    label.as_str(),
                    "host-picker.select-all"
                        | "host-picker.select-none"
                        | "host-picker.use"
                        | "button-cancel"
                )
            })
            .collect()
    } else if file == "remote_keys_dialog.rs" {
        // The folder flow's run button names its count ("Add to 4 hosts"), so
        // its words come from the plural rows `remote-keys.folder-run-add-*` /
        // `-remove-*` and not from one literal: it is drawn as
        // `remote-keys.folder-run` whenever those rows are built.
        let mut labels = panel_labels(&source);
        if source.contains("\"remote-keys.folder-run-add-one\"") {
            labels.push("remote-keys.folder-run".to_string());
        }
        labels
    } else if file == "menu_bar.rs" {
        menu_rows(&source)
            .into_iter()
            .filter(|(_, built)| *built)
            .map(|(label, _)| label)
            .collect()
    } else if file == "ai_palette.rs" {
        // The palette's rows are a **list**, not buttons.
        list_labels(&source)
    } else if file == "context_menu.rs" {
        context_labels(&source)
    } else if file == "chrome.rs" {
        // The **toolbar**'s buttons and the **Files page**'s controls: the
        // toolbar's words are literals in the table and the page's are the
        // catalogue's keys, and both are the window's own. The **Diagnostics
        // page**'s foot is drawn here too — the page's model is the
        // window's, and the words are the catalogue's keys.
        let mut labels = toolbar_labels(&source);
        labels.extend(files_page_labels(&source));
        labels.extend(diagnostics_page_labels(&source));
        labels.extend(help_page_labels(&source));
        // The **page's close control**: the `✕` in the header of the page
        // that is showing — the one control every page has, and the one the
        // table has to say something about.
        labels.extend(page_close_labels(&source));
        labels
    } else if file == "commands_page.rs" {
        // The **Commands page**'s own words — the catalogue's keys, in the
        // page's own list (`COMMANDS_ROW_KEYS`), the way the Files page's
        // controls are read out of theirs.
        commands_page_labels(&source)
    } else if file == "onboarding.rs" {
        onboarding_labels(&source)
    } else if file == "file_dialog.rs" {
        // The picker is the **operating system's** dialog: the window draws
        // no button for it, so its questions are read out of the picker's own
        // list.
        picker_labels(&source)
    } else if file == "settings_page.rs" {
        // The page is not a `ModalButton` panel: it is drawn by `chrome.rs` out
        // of `settings_page`'s model. Its controls' words are one list there,
        // which the painter and this reader both take.
        settings_page_labels(&source)
    } else if file == "app.rs" {
        // The window's own **panels'** buttons and choices — and the
        // **notices'** three sentences: a fact is a thing the window draws,
        // and the table has to say what the CLI does about it.
        let mut labels = panel_labels(&source);
        labels.extend(notice_labels(&source));
        // The **actions an empty or damaged list offers**: the sidebar's
        // *Restore from backup* is a catalogue key written in the window's own source.
        labels.extend(empty_action_labels(&source));
        labels
    } else {
        panel_labels(&source)
    }
}

/// The **Commands page**'s own words — the catalogue's keys.
///
/// The page draws no button: its rows are the **commands**, and the words it
/// draws around them are the catalogue's keys — the summary and the rows'
/// detail.
fn commands_page_labels(source: &str) -> Vec<String> {
    let Some(start) = source.find("pub const COMMANDS_ROW_KEYS") else {
        return Vec::new();
    };
    let block = &source[start..];
    let end = block.find("];").unwrap_or(block.len());
    literals(&block[..end])
}

/// The **notices'** three sentences — the catalogue's keys.
///
/// A notice is a **fact** the window draws in its corner, and the keys are
/// the three facts the window raises today: a transfer finished, a key saved
/// and a host key pinned.
fn notice_labels(source: &str) -> Vec<String> {
    let mut labels = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find("tr!(") {
        rest = &rest[at + "tr!(".len()..];
        let Some(key) = leading_literal(rest) else {
            continue;
        };
        if key.starts_with("notice.") {
            labels.push(key);
        }
    }
    labels
}

/// The entry of the table for a GUI action.
fn entry_for(file: &str, label: &str) -> Option<&'static Entry> {
    PARITY.iter().find(|e| e.file == file && e.label == label)
}

/// The window's files that draw a panel button — the files of
/// `crates/emuterra-ui/src` that call `ModalButton::new(`.
///
/// **The walk, not a list.**
///
/// **The whole tree, and named the way the table names it.** The walk goes into
/// `src/app/` and `src/chrome/` and answers with the table's own file name for
/// them — the table reads those two trees under the aliases `app.rs` and
/// `chrome.rs` (`gui_source`), so a panel added inside either is seen under the
/// name the table is written with.
fn panels_with_a_button() -> Vec<String> {
    let dir = ui_source_dir();
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    collect_rust_sources(&dir, &mut paths);
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} has to be readable: {e}", path.display()));
        if source.contains("ModalButton::new(") {
            // The table's name for this file: the two split trees by their
            // alias, every other file by its own name.
            let aliased = table_name_for(&path, &dir);
            if !found.contains(&aliased) {
                found.push(aliased);
            }
        }
    }
    found
}

/// The parity table's **name** for a file of the window's tree: the two split
/// trees by their alias (`app/…` → `app.rs`, `chrome/…` → `chrome.rs`, the map
/// [`gui_source`] reads), every other file by its own name.
fn table_name_for(path: &std::path::Path, dir: &std::path::Path) -> String {
    let relative = path.strip_prefix(dir).unwrap_or(path);
    relative
        .components()
        .next()
        .and_then(|first| first.as_os_str().to_str())
        .filter(|first| matches!(*first, "app" | "chrome"))
        .map_or_else(
            || {
                path.file_name()
                    .expect("a `.rs` file has a name")
                    .to_string_lossy()
                    .into_owned()
            },
            |first| format!("{first}.rs"),
        )
}

/// The window's files that build a **choice** — the files under
/// `crates/emuterra-ui/src` that build a `ModalRow::Select`, named the way the
/// table names them.
fn panels_with_a_choice() -> Vec<String> {
    let dir = ui_source_dir();
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    collect_rust_sources(&dir, &mut paths);
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} has to be readable: {e}", path.display()));
        if !select_rows(&source).is_empty() {
            let aliased = table_name_for(&path, &dir);
            if !found.contains(&aliased) {
                found.push(aliased);
            }
        }
    }
    found
}

/// Every `Select` row the window builds, with the table's name for the file
/// that builds it.
fn select_rows_of_the_window() -> Vec<(String, SelectLabel)> {
    let dir = ui_source_dir();
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    collect_rust_sources(&dir, &mut paths);
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} has to be readable: {e}", path.display()));
        for row in select_rows(&source) {
            found.push((table_name_for(&path, &dir), row));
        }
    }
    found
}

/// **The walk is not empty** — the control of the discovery test.
///
/// A walk that finds nothing passes `every_panel_with_a_button_is_in_the_parity_table`
/// for ever, so the control says what the walk has to see: the three panels
/// that draw a button each.
#[test]
fn the_parity_walk_finds_the_panels_that_draw_a_button() {
    let found = panels_with_a_button();
    assert!(
        !found.is_empty(),
        "the walk over {} found no file with a `ModalButton::new(`; a walk that \
         finds nothing would pass the discovery test for ever",
        ui_source_dir().display()
    );
    for file in ["keybindings_page.rs", "keygen_dialog.rs", "hosts_page.rs"] {
        assert!(
            found.iter().any(|found| found == file),
            "the walk has to see `{file}`, one of the known panels: {found:?}"
        );
    }
}

/// **Every panel with a button is in the parity table**.
///
/// This test is what keeps the **gap from growing**: it walks
/// `crates/emuterra-ui/src/*.rs`, finds every file that draws a
/// `ModalButton::new(`, and fails — **naming the file** — when the table does
/// not read it.
#[test]
fn every_panel_with_a_button_is_in_the_parity_table() {
    let found = panels_with_a_button();
    let missing: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|file| !GUI_FILES.contains(file))
        .collect();
    assert!(
        missing.is_empty(),
        "the window draws a panel button in {}, and `GUI_FILES` does not read it\n  \
         add the file — and a parity row for each of its buttons — to \
         `crates/emuterra-cli/tests/cli.rs`, or take the button away: a panel \
         this table does not see is a panel whose CLI parity is never checked",
        missing
            .iter()
            .map(|file| format!("`{file}`"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// **Every panel button of the two split trees has a parity row**.
///
/// The discovery test above says that a **file** with a button is read by the
/// table; it does not say that every **button** in that file is. For the two trees
/// the table reads under one alias (`app.rs` for `src/app/**`, `chrome.rs` for
/// `src/chrome/**`) that gap was open in a way the top-level files are not: a new
/// button in a file the table already reads lands with no row and no red test,
/// because the file's name is already in `GUI_FILES`.
///
/// The labels that have no row today are **named here**, so the gap is measured
/// rather than wished away, and a new one turns the test red. Each is either a row
/// to write — a CLI command, or a `Parity::Visual` that says why no command is
/// owed — or a word that is not a product action at all.
#[test]
fn every_panel_button_of_the_split_trees_has_a_parity_row() {
    const UNCOVERED: &[&str] = &[];
    // **The control of the walk**: a test that reads nothing passes for ever, so
    // the two trees have to answer with the words they really draw. The numbers are
    // the window's own, and a drop to zero is this test failing for the right
    // reason — the reader broke, not the table.
    for file in ["app.rs", "chrome.rs"] {
        assert!(
            built_labels(file).len() >= 10,
            "`{file}` is read as a tree of panel files and answered with fewer than ten \
             labels — the reader is broken and this test would pass for nothing"
        );
    }
    let mut missing: Vec<String> = Vec::new();
    for file in ["app.rs", "chrome.rs"] {
        for label in built_labels(file) {
            if PARITY
                .iter()
                .any(|entry| entry.file == file && entry.label == label)
                || UNCOVERED.contains(&label.as_str())
            {
                continue;
            }
            missing.push(format!("`{file}`: `{label}`"));
        }
    }
    assert!(
        missing.is_empty(),
        "the window draws these panel rows and the parity table says nothing about them \
         :\n  {}\n  write the row — a command, or a Visual that says why \
         none is owed — or take the row out of the window",
        missing.join("\n  ")
    );
}

/// **The walk over the choices is not empty** — the control of the two guards
/// that follow, for the same reason [`the_parity_walk_finds_the_panels_that_draw_a_button`]
/// exists over the buttons: a walk that finds nothing passes its guards for
/// ever. The numbers are the window's own, and a drop is this test failing for
/// the right reason — the reader broke, not the table.
#[test]
fn the_parity_walk_finds_the_panels_that_offer_a_choice() {
    let files = panels_with_a_choice();
    assert!(
        !files.is_empty(),
        "the walk over {} found no file that builds a `ModalRow::Select`; a walk that \
         finds nothing would pass `every_panel_with_a_choice_is_in_the_parity_table` for ever",
        ui_source_dir().display()
    );
    for file in [
        "connect_dialog.rs",
        "keygen_dialog.rs",
        "tunnel_form.rs",
        // The choice the window builds out of the **sheet's** field list. It
        // is seen under the tree's alias.
        "app.rs",
    ] {
        assert!(
            files.iter().any(|found| found == file),
            "the walk has to see `{file}`, one of the panels that offer a choice: {files:?}"
        );
    }
    let rows = select_rows_of_the_window();
    assert!(
        rows.len() >= 10,
        "the window's choices are built as `Select` rows and the walk answered with {}: \
         a reader that reads less is a guard that passes for nothing",
        rows.len()
    );
    assert!(
        rows.iter().any(|(file, row)| file == "app.rs"
            && matches!(row, SelectLabel::SheetField(label)
                if label == "session-sheet.startup-macro")),
        "the sheet's *Startup macro* row is the choice this guard was written for: a walk \
         that no longer follows its borrowed label to `session_sheet.rs` would let the \
         parity row go stale and the next such row join the window quietly"
    );
    // **The two readers name the same rows** (the sensitivity guard for the line
    // that adds a `Select`'s written label to `panel_labels`). The existence test
    // checks every table row against `built_labels`, and the choice test checks
    // every built choice against the table; if only the *choice* reader saw a
    // `Select`, its row would be a claim the existence test could not find — a red
    // suite that points at the table instead of at the broken reader. So the walk's
    // own labels have to be the labels the table is checked against.
    for (file, row) in &rows {
        if file == "modal.rs" {
            continue;
        }
        let (under, label) = match row {
            SelectLabel::Written(label) => (file.as_str(), label.clone()),
            SelectLabel::SheetField(label) => ("session_sheet.rs", label.clone()),
            SelectLabel::Borrowed(_) => continue,
        };
        assert!(
            built_labels(under).contains(&label),
            "the choice reader names `{label}` under `{under}` and `built_labels` does not: \
             the row the table writes for it cannot be checked against the window at all"
        );
    }
    for label in sheet_combo_labels() {
        assert!(
            built_labels("session_sheet.rs").contains(&label),
            "the sheet's combo field `{label}` is a choice the person can make and \
             `built_labels` does not name it, so the table's answer for it is unchecked"
        );
    }
}

/// **Every panel that offers a choice is read by the parity table**.
///
/// The walk finds the files that build a `ModalRow::Select`, and fails —
/// **naming the file** — when `GUI_FILES` does not read it. The startup macro's
/// parity row could not be found by the button guard: the sheet's *Advanced*
/// tab offers the choice as a `Select`, its CLI half shipped with it (`bookmark
/// edit --startup-macro`), and no test said a word.
#[test]
fn every_panel_with_a_choice_is_in_the_parity_table() {
    /// The file that **defines** the row kind builds the row it defines:
    /// `ModalRow::select`'s own body is a `ModalRow::Select { .. }`, and it
    /// draws no panel, so the table reads no rows from it. Named here so the
    /// day the vocabulary moves file the guard says so instead of going quiet.
    const VOCABULARY: &[&str] = &["modal.rs"];
    let found = panels_with_a_choice();
    let missing: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|file| !GUI_FILES.contains(file) && !VOCABULARY.contains(file))
        .collect();
    assert!(
        missing.is_empty(),
        "the window builds a `ModalRow::Select` in {}, and `GUI_FILES` does not read it\n  \
         add the file — and a parity row for each of its choices — to \
         `crates/emuterra-cli/tests/cli.rs`, or take the choice out of the window: a panel \
         this table does not see is a panel whose CLI parity is never checked",
        missing
            .iter()
            .map(|file| format!("`{file}`"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// The window's choices that joined the window while the guard walked buttons, each
/// with the CLI's half beside it. Every one needs a row — a **command**, or a
/// `Visual` that says why none is owed — and the day it has one, its line goes out of
/// this list. The window's choices that have **no** parity row.
///
/// A choice that joins the window with no row turns the suite red; a line added here
/// is a gap on the record, with its owner and its answer named, and the guard below
/// fails when a listed choice stops being built.
const CHOICES_WITHOUT_A_ROW: &[(&str, &str, &str)] = &[];

/// A `Select` that borrows its words from the field it was handed, so the
/// construction names no row of its own: `app/modals/session.rs`'s
/// `FieldKind::Combo` arm. The fields that arm can draw are the sheet's own
/// combo list, which the guard checks **one by one** — so the exception is
/// dispositioned and not a hole, and a new borrowed row turns the suite red.
const BORROWS_ITS_WORDS: &[(&str, &str)] = &[("app.rs", "field.label.clone()")];

/// **Every choice the window draws has a parity row**.
///
/// The two guards over the buttons say that a **file** with a button is read and
/// that every **button** in the two aliased trees has a row. Neither said
/// anything about a **choice**, so the sheet's *Startup macro* row shipped its
/// shell half with no row and no red test. This guard walks the whole tree,
/// reads each `Select` construction, and asks the table about the row it builds:
/// by the **key written at the row** (`label: tr!("…")`), or — when the row
/// borrows the words of a property-sheet field, as *Startup macro* does — by
/// that field's own label, under `session_sheet.rs`.
///
/// The choices with no parity row are named in [`CHOICES_WITHOUT_A_ROW`].
#[test]
fn every_select_row_of_the_window_has_a_parity_row() {
    // **The control of the reader**: the sheet's combo list is what makes the
    // borrowed arm above an answer rather than a name, so it has to answer.
    let combos = sheet_combo_labels();
    assert!(
        combos.len() >= 2,
        "`session_sheet.rs` draws its fixed choices as combo fields and the reader named \
         {}: a reader that reads nothing would let the borrowed arm pass for nothing",
        combos.len()
    );

    let mut missing: Vec<String> = Vec::new();
    let mut unseen = CHOICES_WITHOUT_A_ROW.to_vec();
    for (file, row) in select_rows_of_the_window() {
        // The row kind's own home is not a panel.
        if file == "modal.rs" {
            continue;
        }
        let (under, label) = match row {
            SelectLabel::Written(label) => (file.clone(), label),
            SelectLabel::SheetField(label) => ("session_sheet.rs".to_string(), label),
            SelectLabel::Borrowed(words) => {
                assert!(
                    BORROWS_ITS_WORDS.contains(&(file.as_str(), words.as_str())),
                    "`{file}` builds a `Select` whose label is `{words}` — a row this \
                     reader cannot name. Disposition the rows that arm can draw (the sheet's \
                     combo fields are checked here by their own labels) or write the words \
                     at the row, so the table can answer for it"
                );
                continue;
            }
        };
        if PARITY
            .iter()
            .any(|entry| entry.file == under && entry.label == label)
        {
            continue;
        }
        if !CHOICES_WITHOUT_A_ROW
            .iter()
            .any(|(at, listed, _)| *at == under && *listed == label)
        {
            missing.push(format!("`{under}`: `{label}` (built in `{file}`)"));
            continue;
        }
        unseen.retain(|(at, listed, _)| *at != under || *listed != label);
    }
    for label in combos {
        if PARITY
            .iter()
            .any(|entry| entry.file == "session_sheet.rs" && entry.label == label)
        {
            continue;
        }
        if CHOICES_WITHOUT_A_ROW
            .iter()
            .any(|(at, listed, _)| *at == "session_sheet.rs" && *listed == label)
        {
            unseen.retain(|(at, listed, _)| *at != "session_sheet.rs" || *listed != label);
            continue;
        }
        missing.push(format!(
            "`session_sheet.rs`: `{label}` (the sheet's combo field)"
        ));
    }
    assert!(
        missing.is_empty(),
        "the window offers these choices and the parity table says nothing about them \
         :\n  {}\n  write the row — a command, or a \
         Visual that says why none is owed — or take the choice out of the window",
        missing.join("\n  ")
    );
    assert!(
        unseen.is_empty(),
        "the list of choices without a parity row names {}, and the window no longer \
         builds them: a recorded gap that has closed has to be taken out of the list, \
         or the guard stops measuring",
        unseen
            .iter()
            .map(|(file, label, _)| format!("`{file}`: `{label}`"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// The **commands this build has**, read from the program's own help.
///
/// A build without the `trust` or the `ai` feature has **no** subcommand for
/// the feature: the program's answer is *unrecognized subcommand*, and there
/// is nothing there to ask for a help.
///
/// The set is read from the **program**, not from a hand-written list, so it
/// cannot drift away from what the program really has. The names come from
/// the help's own *Commands* section, and the **aliases** with them — a row
/// may name `password` where the command is `secret`. The help of a command —
/// **asked once**.
///
/// The parity table has a row per menu row and per panel button, and many of
/// the rows name the **same** command: the table's rows are the window's
/// buttons, and a window's buttons often share one command. The program is
/// deterministic for `--help`, so the answer of a command that was already
/// asked for is the answer that is used again — the claim is the same claim,
/// asked once.
fn command_help(command: &[&str]) -> &'static Output {
    static CACHE: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, &'static Output>>,
    > = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let key = command.join(" ");
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(out) = cache.get(&key) {
        return out;
    }
    let out: &'static Output = Box::leak(Box::new(run(command)));
    cache.insert(key, out);
    out
}

/// The commands of **this** build — the program's own help, asked once.
///
/// The help is asked with the **settings of nobody**: the program reads the
/// settings of the person who runs it, and on Windows there is no
/// environment variable that moves the settings directory, so a machine
/// whose settings say `sr-Latn` answers with a Serbian command list and
/// this parser — which reads the English one — finds nothing. The list of
/// the commands of the build is a fact about the **build**, and it must not
/// depend on the machine it is asked on.
fn built_subcommands() -> std::collections::BTreeSet<String> {
    let out = run_isolated(&["--help"]);
    let text = stdout(&out);
    let mut names = std::collections::BTreeSet::new();
    let mut in_commands = false;
    for line in text.lines() {
        if line.trim() == "Commands:" {
            in_commands = true;
            continue;
        }
        if !in_commands {
            continue;
        }
        // The section ends at the first line that is not a command row.
        if line.trim().is_empty() {
            break;
        }
        let trimmed = line.trim_start();
        if !line.starts_with("  ") || trimmed.is_empty() {
            break;
        }
        let name = trimmed
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        if !name.is_empty() {
            names.insert(name);
        }
        // The aliases are in the row's own brackets: `[alias: kh]` or
        // `[aliases: password, pw]`.
        if let Some(start) = trimmed.find("[alias") {
            let rest = &trimmed[start..];
            if let Some(end) = rest.find(']') {
                let inside = &rest[1..end];
                let list = inside
                    .split_once(':')
                    .map(|(_, list)| list)
                    .unwrap_or_default();
                for alias in list.split(',') {
                    let alias = alias.trim();
                    if !alias.is_empty() {
                        names.insert(alias.to_string());
                    }
                }
            }
        }
    }
    names
}

/// The commands a **feature** owns: a build without the feature has no such
/// subcommand at all.
///
/// The list is **measured**, and the test below says so out loud when a
/// command of the table is missing from a build and is not on this list — a
/// new feature-gated command has to be added here, or the plain route stays
/// red.
const FEATURE_GATED_COMMANDS: &[&str] = &[
    "ai", "askpass", "diff", "edit", "exec", "get", "macro", "mcp", "put", "run", "sftp", "ssh",
    "sync", "transfer", "tunnel",
];

/// The **flags** a feature owns, and whether **this build** has that feature:
/// a build without the feature has no such flag on its command, and the flag's
/// own name cannot be in that command's help.
///
/// The list is **measured**, and the parity test says so out loud when a
/// mention is missing in a build and is not on this list — a new feature-gated
/// flag has to be added here, or the plain route stays red.
const FEATURE_GATED_MENTIONS: &[(&str, bool)] = &[("--startup-macro", cfg!(feature = "trust"))];

/// **Every built GUI action has a CLI command** — and every command in the
/// table really is a command of this program.
#[test]
fn every_built_gui_action_has_a_cli_command() {
    // The commands of **this** build, and the answer to "is this the shipped
    // build": the shipped one has both features, and every row of the table is
    // checked there.
    let built = built_subcommands();
    let reduced_build = !(cfg!(feature = "trust") && cfg!(feature = "ai"));
    for file in GUI_FILES {
        for label in built_labels(file) {
            let entry = entry_for(file, &label).unwrap_or_else(|| {
                panic!(
                    "the GUI action `{label}` of `{file}` has no CLI command\n  \
                     add it to the parity table, or say why it needs none\n  \
                     (a function that is only in the GUI breaks CLI parity)"
                )
            });
            let (command, mentions) = match &entry.parity {
                Parity::Command {
                    command,
                    mentions,
                    note,
                } => {
                    // The note is **not** decoration: it says what the command
                    // does besides the button and what it leaves out — the
                    // half of the parity that a command's name cannot say.
                    assert!(
                        !note.is_empty(),
                        "the row for `{}` of `{}` has to say what the command does \
                         besides the button",
                        entry.label,
                        entry.file
                    );
                    (command.to_vec(), *mentions)
                }
                Parity::Visual(reason) => {
                    assert!(
                        !reason.is_empty(),
                        "the row for `{}` of `{}` has to say why it needs no command",
                        entry.label,
                        entry.file
                    );
                    continue;
                }
            };
            let mut args: Vec<&str> = command.clone();
            args.push("--help");
            // The **commands this build does not have** are the ones a
            // **feature** owns: a build without `trust` or without `ai` has
            // no such subcommand at all, and asking it for its help asks a
            // question the program cannot answer.
            //
            // The **rows stay in the table** — the table is the record of what
            // the window offers and what the command line answers, and a row
            // taken out when the feature is off would stop being a record at
            // all. Only the **run** of the command is skipped, so the shipped
            // build (`trust,ai`) still holds every row to its `--help`, and
            // the `trust,ai` route is not weakened.
            let first = command.first().copied().unwrap_or_default();
            // An **empty** command is the program's own help (`emt
            // --help`), and the program is always there.
            if !first.is_empty() && !built.contains(first) {
                assert!(
                    reduced_build,
                    "the shipped build has no `emt {first}`, and the parity table names \
                     it: the command has to be built, or the row has to say that it needs none"
                );
                continue;
            }
            let out = command_help(&args);
            assert_eq!(
                code(out),
                0,
                "`emt {} --help` has to work: {}",
                command.join(" "),
                stderr(out)
            );
            if !mentions.is_empty() {
                // A **feature-gated flag** is not in the help of a build
                // without that feature — the flag itself is behind it — so
                // the mention cannot be there. In the shipped build the
                // check stands.
                let gated = FEATURE_GATED_MENTIONS
                    .iter()
                    .any(|(mention, feature_is_built)| *mention == mentions && !feature_is_built);
                assert!(
                    gated || stdout(out).contains(mentions),
                    "`emt {} --help` has to mention `{}`:\n{}",
                    command.join(" "),
                    mentions,
                    stdout(out)
                );
            }
        }
    }
}

/// **Every command the table names is built, or a feature owns it**.
///
/// The parity test above skips a row whose command **this build** does not
/// have — the rows of a command that a feature owns. That skip is only
/// allowed for a command that is on the **measured** list of the
/// feature-gated ones: a command that is missing for any other reason is a
/// defect, and the plain `cargo test --workspace` route says so instead of
/// passing quietly.
///
/// In the **shipped** build the list is not consulted: every command of the
/// table is there, and the test above checks them all.
#[test]
fn every_command_the_table_names_is_built_or_a_feature_owns_it() {
    let built = built_subcommands();
    let mut missing: Vec<String> = Vec::new();
    for entry in PARITY {
        let Parity::Command { command, .. } = &entry.parity else {
            continue;
        };
        let first = command.first().copied().unwrap_or_default();
        if first.is_empty() {
            // The program's own help — the program is always there.
            continue;
        }
        if !built.contains(first) && !missing.iter().any(|m| m == first) {
            missing.push(first.to_string());
        }
    }
    for command in &missing {
        assert!(
            FEATURE_GATED_COMMANDS.contains(&command.as_str()),
            "the table names `emt {command}`, and this build has no such command: \
             it is neither built nor on the list of the feature-gated commands \
             ({}) — a command that is missing for another reason is a defect, and the \
             plain `cargo test --workspace` route must not pass quietly",
            FEATURE_GATED_COMMANDS.join(", ")
        );
    }
}

/// **The example names its panels through the catalogue**.
///
/// `crates/emuterra-ui/examples/shell.rs` prints the state the window is
/// showing, and the proof scripts (`ci/connect-proof.sh`) wait for those
/// words. The example named the **changed host-key panel** by its **drawn
/// words** — `"The host key has changed"` — and no catalogue has that
/// sentence: the catalogue's title is the owner-preserved shout *HOST KEY
/// CHANGED — possible attack*. The arm could therefore never match, and the
/// word a script would have waited for was never printed (and in another
/// language, never would be).
///
/// The panel is named through its **catalogue key** now, the way the password
/// panel always was, so a Serbian run answers too. This test says so by
/// reading the example: the drawn words are gone and the keys are there.
#[test]
fn the_example_names_its_panels_through_the_catalogue() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../emuterra-ui/examples/shell.rs");
    let text = std::fs::read_to_string(&path).expect("the example is read");
    let catalogue = english_catalogue();
    for key in ["host-key.unknown-title", "host-key.changed-title"] {
        assert!(
            catalogue.contains_key(key),
            "the catalogue has no `{key}`: the example would name a panel that does not exist"
        );
        assert!(
            text.contains(&format!("tr!(\"{key}\")")),
            "the example names the panel through the catalogue key `{key}`, and not through \
             the words the catalogue happens to be drawing it in:\n{text}"
        );
    }
    for drawn in [
        "\"The host key is not known\"",
        "\"The host key has changed\"",
    ] {
        assert!(
            !text.contains(drawn),
            "the example names no panel by its drawn words ({drawn}): a sentence the \
             catalogue does not have is a sentence the program never says"
        );
    }
}

/// **Every migrated page has a parity row**.
///
/// The ten purposes that are not questions became **pages**, and a page's
/// **actions** are the panel's actions — the buttons did not move, so the
/// table's rows for them did not move either. This test says so **by name**:
/// each page's **entry point** — the row a person clicks to open it — has a
/// row in the table, so the CLI's answer to that page is on the record.
///
/// ## Why the entry points and not the pages
///
/// Because the table's rows name **actions the window draws**, and a page is
/// not an action: it is the surface the action opens. The row that opens a
/// page is what the CLI's answer is about — `emt hosts` is the answer to
/// *Manage hosts…*, and the manager's own page is where that command's work
/// shows up.
#[test]
fn every_migrated_page_has_a_parity_row() {
    for (file, label) in [
        // The **host manager** — `emt hosts`.
        ("menu_bar.rs", "Manage hosts…"),
        // The **import checklist** — `emt import`.
        ("menu_bar.rs", "Import from SSH config…"),
        ("menu_bar.rs", "Import from another program…"),
        // The **export form** — `emt export`.
        ("menu_bar.rs", "Export sessions…"),
        // The **key generator** — `emuterra keygen`.
        ("menu_bar.rs", "Generate key…"),
        // The **syntax editor** — `emt syntax`.
        ("context_menu.rs", "Syntax definitions…"),
        // The **connect form** — `emt ssh`.
        ("menu_bar.rs", "New session…"),
        // The **parallel run** — `emuterra parallel`.
        ("menu_bar.rs", "Run on many hosts…"),
        // The **tunnels' form** — `emt tunnel`.
        ("menu_bar.rs", "Tunnels…"),
        // The **updater** — `emt update`.
        ("menu_bar.rs", "Check for updates…"),
        // The **folder key** and the **folder checklist** — `emt key`.
        ("context_menu.rs", "Folder key…"),
        ("context_menu.rs", "Rotate keys in group…"),
        ("context_menu.rs", "Install key in group…"),
        // The **rotation** — `emt key rotate`.
        ("context_menu.rs", "Rotate key…"),
        // The **preset forms** — `emt preset`.
        ("hosts_page.rs", "host-manager.new"),
        // The **move to window** list — the window's own.
        ("context_menu.rs", "Move to window…"),
    ] {
        assert!(
            entry_for(file, label).is_some(),
            "the migrated page's entry point `{label}` of `{file}` has no parity row"
        );
    }
}

/// **The table cannot rot.** Every row of it has to name a GUI action that
/// the window really draws — otherwise the table would keep a claim about a
/// button that was renamed or removed, and the test above would pass for the
/// wrong reason.
#[test]
fn every_row_of_the_parity_table_names_a_gui_action_that_exists() {
    for entry in PARITY {
        let labels = built_labels(entry.file);
        assert!(
            labels.contains(&entry.label.to_string()),
            "the parity table names `{}` of `{}`, and the window does not draw it:\n  {:?}",
            entry.label,
            entry.file,
            labels
        );
    }
}

/// **A row that says "not built" is a row that lies about the program**.
///
/// Four rows of the table used to say that the CLI's half did not exist: *Close
/// tab*, *New session…*, *Split into four* and the Connect dialog's *Connect*.
/// All four are **built** now — `emt close`, `emt ssh` and
/// `emt open --layout quad` — and a row that says otherwise would send a
/// reader to a command that is not there.
///
/// The rule is the table's: **no row says that something is not built**, and
/// the four rows that said so are commands.
#[test]
fn no_visual_row_says_not_built_any_more() {
    for entry in PARITY {
        let text = match &entry.parity {
            Parity::Command { note, .. } => *note,
            Parity::Visual(reason) => *reason,
        };
        assert!(
            !text.contains("not built"),
            "the row for `{}` of `{}` says that something is not built, and it is: {text}",
            entry.label,
            entry.file
        );
    }
    for (file, label) in [
        ("menu_bar.rs", "Close tab"),
        ("menu_bar.rs", "New session…"),
        ("menu_bar.rs", "Split into four"),
        ("connect_dialog.rs", "button-connect"),
    ] {
        let entry = entry_for(file, label).expect("the row is in the table");
        assert!(
            matches!(entry.parity, Parity::Command { .. }),
            "the row for `{label}` of `{file}` is a command now"
        );
    }
}

/// **A row that is not built is not a parity claim** — and the one that is
/// not built is named here, so that the day it is built the table has to
/// answer for it.
///
/// The *Macros* menu's **last** not-built row — *Record a macro…* — is
/// **built** now, so the list of rows the window draws disabled is
/// **empty**. The test stays, because the day another row is drawn disabled
/// the table has to answer for it again.
#[test]
fn a_row_that_is_not_built_is_not_a_parity_claim() {
    let source = gui_source("menu_bar.rs");
    let not_built: Vec<String> = menu_rows(&source)
        .into_iter()
        .filter(|(_, built)| !*built)
        .map(|(label, _)| label)
        .collect();
    assert!(
        not_built.is_empty(),
        "the rows the window draws disabled, with the phase that builds them: {not_built:?}"
    );
    for label in &not_built {
        for file in GUI_FILES {
            assert!(
                entry_for(file, label).is_none(),
                "`{label}` is not built, so it is not a parity claim"
            );
        }
    }
}

/// **Stopping a tunnel the *window* owns is an exemption**.
///
/// The window's tunnels are the ones it opened: the panel starts and stops
/// them, and there is **no** command that stops them from the shell — the
/// window does not serve the IPC yet, so a command that tried would have
/// nothing to talk to.
///
/// The exemption is **named** in the parity row's note, and this test says so:
/// a row whose note lost the reason would leave a gap nobody could find.
// The **command** is behind the `trust` feature: a build without it has no
// `emt tunnel` at all.
#[cfg(feature = "trust")]
#[test]
fn stopping_a_tunnel_the_window_owns_is_a_named_exemption() {
    let entry = entry_for("menu_bar.rs", "Tunnels…").expect("the row is in the table");
    let Parity::Command { command, note, .. } = &entry.parity else {
        panic!("the tunnels panel has a command")
    };
    assert_eq!(command, &["tunnel"], "the command is the tunnels' one");
    assert!(
        note.contains("the window's IPC"),
        "the note names the exemption's reason: {note}"
    );
    assert!(
        note.contains("Exemption"),
        "the note says that the stopping is an exemption: {note}"
    );

    // And the command line has **no** way to stop a tunnel the window owns:
    // the sub-commands are the ones of the **file** and of the **bookmarks**.
    let out = run(&["tunnel", "--help"]);
    assert_eq!(code(&out), 0, "the command works: {}", stderr(&out));
    let help = stdout(&out);
    for sub in ["ls", "add", "rm", "start", "status"] {
        assert!(
            help.contains(sub),
            "the command has the `{sub}` sub-command:\n{help}"
        );
    }
}

/// **Playing a macro into a window's pane is a command** (`emt macro play`).
///
/// The *Macros* panel's **Play** button maps to `emt macro play`, and the
/// recording's parity row says that the playing is reachable from the shell.
// The **command** is behind the `trust` feature: a build without it has no
// `emt macro` at all.
#[cfg(feature = "trust")]
#[test]
fn playing_a_macro_into_a_pane_is_the_macro_play_command() {
    // The panel's *Play* button draws no row of its own in the table (the
    // panel's buttons are not scanned); the *Record* row carries the mapping,
    // and the command exists with its `--tab` flag.
    let help = stdout(&run(&["macro", "play", "--help"]));
    assert!(help.contains("--tab"), "{help}");
    let record = entry_for("menu_bar.rs", "Record macro…").expect("the row is in the table");
    let Parity::Visual(reason) = &record.parity else {
        panic!("the recording needs no command")
    };
    assert!(reason.contains("macro play"), "{reason}");
    assert!(reason.contains("window"), "{reason}");
}

/// **The new menu row has its parity row**.
///
/// The window's row and the table's row are **one feature**: the menu row is
/// *Terminal → Commands…*, and the table's row is the answer to "what does the
/// CLI do about it". A row that is built and has no answer fails the build
/// (`every_built_gui_action_of_phase_1d_has_a_cli_command`), and this test says
/// **which** row it is about, so a rename of the menu's label cannot leave the
/// table quietly behind.
#[test]
fn the_new_menu_row_has_its_parity_row() {
    let entry = entry_for("menu_bar.rs", "Commands…").expect("the row is in the table");
    match &entry.parity {
        Parity::Visual(reason) => {
            assert!(!reason.is_empty(), "the row says why it needs no command");
            assert!(
                reason.contains("pane"),
                "the reason says whose the command stack is: {reason}"
            );
        }
        Parity::Command { .. } => {
            panic!("the command list is a **pane's** own, and the CLI has no pane")
        }
    }
}

/// `EMUTERRA_SSH_CONFIG` is honoured by every command that reads the
/// ssh config, not only by `doctor`. The home is an empty directory, so the test
/// fails if the variable is ignored.
#[test]
fn the_ssh_config_variable_is_honoured_by_hosts_show_and_validate() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("ssh_config");
    std::fs::write(&cfg, "Host web-1\n  HostName 192.0.2.10\n  User deploy\n").unwrap();
    let home = tempfile::tempdir().unwrap();
    let with_env = |args: &[&str]| {
        cli()
            .args(args)
            .env("NO_COLOR", "1")
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("EMUTERRA_SSH_CONFIG", &cfg)
            .output()
            .expect("emuterra starts")
    };
    let o = with_env(&["hosts"]);
    assert!(stdout(&o).contains("web-1"), "{}{}", stdout(&o), stderr(&o));
    let o = with_env(&["show", "web-1"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("192.0.2.10"), "{}", stdout(&o));
    let o = with_env(&["validate"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("1 host"), "{}", stdout(&o));
}

/// A settings file whose IPC endpoint is a throwaway path, so a CLI test
/// never talks to a window that happens to be running on this machine.
fn session_cli_config() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("session-test-ipc.sock");
    let settings = dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "cli.ipc_path = {socket:?}\ncli.open_spawns = false\n",
            socket = socket.to_string_lossy()
        ),
    )
    .unwrap();
    (dir, settings)
}

/// `emt session --help` lists the two session commands.
#[test]
fn session_help_lists_run_and_wait() {
    let o = run_isolated(&["session", "--help"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("run"), "{out}");
    assert!(out.contains("wait"), "{out}");
}

/// `emt session run` refuses cleanly when no window is running, with the
/// no-instance exit code.
#[test]
fn session_run_without_a_window_is_exit_9() {
    let (_dir, settings) = session_cli_config();
    let o = run(&[
        "--config",
        settings.to_str().unwrap(),
        "session",
        "run",
        "1",
        "--",
        "echo",
        "hi",
    ]);
    assert_eq!(code(&o), 9, "{}", stderr(&o));
    assert!(
        stderr(&o).contains("no Emuterra window is running"),
        "{}",
        stderr(&o)
    );
}

/// `emt session wait` refuses cleanly when no window is running too.
#[test]
fn session_wait_without_a_window_is_exit_9() {
    let (_dir, settings) = session_cli_config();
    let o = run(&[
        "--config",
        settings.to_str().unwrap(),
        "session",
        "wait",
        "1",
        "--pattern",
        "READY",
    ]);
    assert_eq!(code(&o), 9, "{}", stderr(&o));
    assert!(
        stderr(&o).contains("no Emuterra window is running"),
        "{}",
        stderr(&o)
    );
}

/// `emt session run` requires the command after `--`.
#[test]
fn session_run_requires_the_command() {
    let o = run_isolated(&["session", "run", "1"]);
    assert_eq!(code(&o), 2, "{}", stderr(&o));
}

/// No ssh config at the default place is not an error for
/// `validate`, as it is not for `hosts`; a file the person named still is.
#[test]
fn validate_without_any_ssh_config_says_so_and_exits_0() {
    let home = tempfile::tempdir().unwrap();
    let o = cli()
        .args(["validate"])
        .env("NO_COLOR", "1")
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .env_remove("EMUTERRA_SSH_CONFIG")
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("nothing to validate"), "{}", stdout(&o));
}
