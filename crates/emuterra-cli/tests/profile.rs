//! `--profile` and the global options — through **one** loader.
//!
//! ## What is proved here
//!
//! Six claims, and each of them is about **bytes and exit codes**:
//!
//! 1. **one loader** — every read of `settings.toml` in the CLI goes through
//!    `Ctx::settings`, and a source test fails when a new read appears somewhere
//!    else;
//! 2. a profile **changes** what `config get` prints;
//! 3. the environment variable is the flag — `EMUTERRA_PROFILE=wan` and
//!    `--profile wan` are the same run;
//! 4. a profile that is not there is a **fault** (exit `8`) and the message
//!    names the profiles that are;
//! 5. `config set` is **refused** under a profile (exit `2`): it writes the
//!    base value, and a person who named a profile means the profile's value;
//! 6. `--quiet` leaves the **data** on stdout unchanged and stderr **empty**.
//!
//! ## Why the command is run as a **process**
//!
//! Because "the command exists" is a claim about the program and not about the
//! library: the argument parser, the environment variable, the exit code and
//! the two streams are all part of what a script sees, and a test that calls
//! the library would not see them.
//!
//! ## The boundary
//!
//! Every run names its own `--config` and `--ssh-config`, both inside a
//! temporary directory, and the ssh config **does not exist** — so no test
//! reads the person's own `~/.ssh/config`, and no test dials a host.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The command, with the files of the test and not the person's own.
fn cli(ssh_config: &Path) -> Command {
    let mut c = crate::test_profile::cli();
    c.arg("--ssh-config")
        .arg(ssh_config)
        // The environment must not carry a profile of its own: a test that
        // measures `--profile` has to know what the environment said.
        .env_remove("EMUTERRA_PROFILE")
        .env_remove("EMUTERRA_QUIET")
        .env_remove("EMUTERRA_VERBOSE")
        .env_remove("EMUTERRA_YES")
        .env_remove("EMUTERRA_TIMEOUT")
        .env_remove("EMUTERRA_COLOR");
    c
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

/// A temporary directory with a settings file in it.
///
/// The ssh config is **not** written: the path is named and the file is not
/// there, so a command that reads it says so and stops.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(
            dir.path().join("settings.toml"),
            "terminal.font_size = 14\n\n[profiles.wan]\nterminal.font_size = 20\n\n[profiles.lan]\nterminal.font_size = 18\n",
        )
        .expect("the settings file is written");
        Fixture { dir }
    }

    fn settings(&self) -> PathBuf {
        self.dir.path().join("settings.toml")
    }

    /// A path that does **not** exist — the ssh config of every run here.
    fn ssh_config(&self) -> PathBuf {
        self.dir.path().join("no-such-config")
    }
}

/// Every read of the settings goes through the one loader.
///
/// The rule is checked on the **source**, because the defect it guards against
/// is a second read: a second `Settings::load` in a command is a command that
/// ignores `--profile`. A test that called the library could not see it.
#[test]
fn every_settings_read_in_the_cli_goes_through_one_loader() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<PathBuf> = Vec::new();
    collect_rs(&src, &mut files);
    assert!(
        !files.is_empty(),
        "the scan found no source file at all: the check would pass without looking"
    );

    let mut outside = Vec::new();
    let mut in_loader = 0usize;
    for file in &files {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let text = std::fs::read_to_string(file).expect("the source is readable");
        // The **code** lines only: a line that is a comment is prose, and
        // prose that mentions `Settings::load` is not a second read. A scan
        // that cannot tell prose from code sends the author to delete the
        // reason a fix was made.
        let code_lines: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        let hits = code_lines
            .iter()
            .filter(|l| l.contains("Settings::load"))
            .count();
        if hits == 0 {
            continue;
        }
        if name != "lib.rs" {
            outside.push(format!("{name} ({hits})"));
            continue;
        }
        // In `lib.rs` the read may only be inside the loader — the two
        // methods `Ctx::settings` and `Ctx::settings_lenient`, and nowhere
        // else in the file.
        let start = text
            .find("pub fn settings(&self)")
            .expect("the loader is in lib.rs");
        let end = text
            .find("pub fn profile_keys(")
            .expect("the loader is followed by the profile keys");
        let inside = text[start..end]
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .filter(|l| l.contains("Settings::load"))
            .count();
        in_loader += inside;
        let total = hits;
        assert_eq!(
            inside, total,
            "lib.rs reads the settings outside the loader: {total} reads, {inside} of them inside"
        );
    }
    assert!(
        outside.is_empty(),
        "these files read the settings on their own: {outside:?} — every read goes through \
         `Ctx::settings`"
    );
    assert_eq!(
        in_loader, 2,
        "the loader reads the settings twice (the strict one and the lenient one), not {in_loader}"
    );
}

/// The `.rs` files under a directory, recursively.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// A profile changes what `config get` prints.
///
/// The base value is `14` and the profile's is `20` — and the profile is a
/// layer **on top of** the file, so the rest of the file is untouched.
#[test]
fn a_profile_changes_what_config_get_prints() {
    let f = Fixture::new();
    let without = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "config",
            "get",
            "terminal.font_size",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&without), 0, "{}", stderr(&without));
    assert_eq!(
        stdout(&without).trim(),
        "14.0",
        "without a profile the base value is what the file says"
    );

    let with = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "wan",
            "config",
            "get",
            "terminal.font_size",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&with), 0, "{}", stderr(&with));
    assert_eq!(
        stdout(&with).trim(),
        "20.0",
        "the profile's value is the effective one"
    );
    assert!(
        stderr(&with).contains("wan"),
        "the origin of the value is not said: {}",
        stderr(&with)
    );
}

/// The environment variable is the flag.
///
/// `EMUTERRA_PROFILE=wan` and `--profile wan` are the same run — the flag
/// wins over the environment, but the environment is the flag when the flag is
/// not there.
#[test]
fn the_environment_variable_is_the_flag() {
    let f = Fixture::new();
    let by_flag = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "wan",
            "config",
            "get",
            "terminal.font_size",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&by_flag), 0, "{}", stderr(&by_flag));

    let by_env = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "config",
            "get",
            "terminal.font_size",
        ])
        .env("EMUTERRA_PROFILE", "wan")
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&by_env), 0, "{}", stderr(&by_env));
    assert_eq!(
        stdout(&by_env),
        stdout(&by_flag),
        "the environment variable and the flag are not the same run"
    );

    // And the flag wins over the environment.
    let flag_wins = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "lan",
            "config",
            "get",
            "terminal.font_size",
        ])
        .env("EMUTERRA_PROFILE", "wan")
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&flag_wins), 0, "{}", stderr(&flag_wins));
    assert_eq!(
        stdout(&flag_wins).trim(),
        "18.0",
        "the flag has to win over the environment"
    );
}

/// A profile that is not there is a fault, and the message names the ones that are.
///
/// Exit `8` — the configuration is invalid — and the message has to carry the
/// names, because a person who typed the name wrong has to be able to see the right
/// spelling without reading the source.
#[test]
fn an_unknown_profile_exits_8_and_names_the_profiles() {
    let f = Fixture::new();
    let out = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "nosuchprofile",
            "config",
            "get",
            "terminal.font_size",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(
        code(&out),
        8,
        "an unknown profile is a configuration fault: stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("nosuchprofile"),
        "the message does not name what was refused: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("wan") && stderr(&out).contains("lan"),
        "the message does not name the profiles that are: {}",
        stderr(&out)
    );
    assert!(
        stdout(&out).is_empty(),
        "a refused command printed something: {}",
        stdout(&out)
    );
}

/// `config set` is refused under a profile.
///
/// It writes the **base** value, and a person who named a profile means the
/// profile's value: writing the base one under their feet changes the wrong
/// thing silently. Exit `2` — a usage fault, because the **command** is the
/// wrong one for the situation, and the file is fine.
#[test]
fn config_set_under_a_profile_is_refused() {
    let f = Fixture::new();
    let before = std::fs::read_to_string(f.settings()).expect("the settings file is there");
    let out = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "wan",
            "config",
            "set",
            "terminal.font_size",
            "33",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(
        code(&out),
        2,
        "`config set` under a profile is a usage fault: stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("profiles.wan"),
        "the message does not say where the value goes: {}",
        stderr(&out)
    );
    let after = std::fs::read_to_string(f.settings()).expect("the settings file is there");
    assert_eq!(
        before, after,
        "a refused `config set` wrote to the file anyway"
    );
}

/// `--quiet` leaves the data alone and silences stderr.
///
/// The settings file carries a key the schema does not know, so the command
/// has a **note** to say. Without `--quiet` the note is on stderr; with it,
/// stderr is empty and the data on stdout is **byte for byte** the same.
#[test]
fn quiet_leaves_stdout_unchanged_and_stderr_empty() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "not_a_setting = 1\nterminal.font_size = 14\n")
        .expect("the settings file is written");
    let ssh = dir.path().join("no-such-config");

    let loud = cli(&ssh)
        .args([
            "--config",
            settings.to_str().expect("a path"),
            "config",
            "list",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&loud), 0, "{}", stderr(&loud));
    assert!(
        !stderr(&loud).is_empty(),
        "the note the settings raised is not on stderr: the test proves nothing"
    );

    let quiet = cli(&ssh)
        .args([
            "--config",
            settings.to_str().expect("a path"),
            "--quiet",
            "config",
            "list",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&quiet), 0, "{}", stderr(&quiet));
    assert_eq!(
        stdout(&quiet),
        stdout(&loud),
        "`--quiet` changed the data on stdout"
    );
    assert!(
        stderr(&quiet).is_empty(),
        "`--quiet` left a message on stderr: {}",
        stderr(&quiet)
    );
}

/// The listing says which keys the profile decided.
///
/// A value that came from somewhere else is a value a person has to know the
/// origin of — and the listing is the place where the origin is visible.
#[test]
fn the_listing_marks_the_keys_the_profile_decided() {
    let f = Fixture::new();
    let out = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "wan",
            "config",
            "list",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let text = stdout(&out);
    let row = text
        .lines()
        .find(|l| l.starts_with("terminal.font_size = "))
        .expect("the key is in the listing");
    assert!(
        row.contains("20") && row.contains("wan"),
        "the listing does not say that the profile decided this value: {row}"
    );

    // And the keys the profile does **not** name are not marked.
    let other = text
        .lines()
        .find(|l| l.starts_with("terminal.cursor_style = "))
        .expect("the key is in the listing");
    assert!(
        !other.contains("wan"),
        "a key the profile does not name is marked: {other}"
    );
}

/// The JSON listing carries the profile of the key that has one.
///
/// `--json` is a **contract**, and a contract that does not say where a value
/// came from is a contract that cannot be trusted.
#[test]
fn the_json_listing_carries_the_profile_of_the_key_that_has_one() {
    let f = Fixture::new();
    let out = cli(&f.ssh_config())
        .args([
            "--config",
            f.settings().to_str().expect("a path"),
            "--profile",
            "wan",
            "--json",
            "config",
            "list",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains("\"profile\": \"wan\""),
        "the JSON does not carry the profile: {text}"
    );
}
