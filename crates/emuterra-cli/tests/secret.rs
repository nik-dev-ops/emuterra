//! `emt secret` — the credential store, from the shell.
//!
//! ## What is proved here
//!
//! 1. **The old names still work.** `password` and `pw` are visible aliases of
//!    `secret`, and a script that says `emt password ls` keeps working.
//! 2. **`ls` lists the passphrase keys too**, and says which of the two kinds
//!    every key holds.
//! 3. **A value is never printed** — not by `ls`, not by the JSON, not by an
//!    error, and not by a `Debug`.
//! 4. **`unlock` reports the backend** the store is in.
//! 5. **`secret get` prints the value only with `--reveal`, and nowhere else**.
//! 6. **The shared reader turns the terminal's echo off** at a real terminal,
//!    puts it back after — including when a panic unwinds through the read — and
//!    leaves a **pipe** alone. A read that **cannot** turn the echo off is
//!    refused **before it reads a byte**, and the named `Echo::Kept` exception
//!    still reads. The walk and the panic half drive a **pty** (Unix) or a
//!    **ConPTY** pseudoconsole (Windows); the refusal half drives a plain child
//!    whose standard input is a **pipe** — the one terminal that
//!    deterministically will not hide the typing.
//!
//! ## The store
//!
//! A `MemoryStore`, never the real keyring: the real one is a side effect on
//! the user's machine, and a test that wrote a secret into it would be a test
//! that changes the world.

#![cfg(feature = "trust")]

use std::process::Command;

use emuterra_cli::cmd_secret::{get_with_store, output_with_store, Kind};
use emuterra_cli::{cmd_secret, Ctx, SecretAction};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

/// The secret every test puts in the store.
const MARKER: &str = "MARKER-SECRET-123";

fn ctx() -> Ctx {
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: None,
        bookmarks_path: None,
        vault_path: None,
        ..Default::default()
    }
}

fn a_store_with_one_password() -> (MemoryStore, SecretKey) {
    let store = MemoryStore::new();
    let key = SecretKey::ssh("192.0.2.82", 22, "root");
    store
        .set(&key, &Secret::new(MARKER))
        .expect("the secret is stored");
    (store, key)
}

fn a_passphrase_key() -> SecretKey {
    SecretKey {
        service: emuterra_secrets::SERVICE_SSH.to_string(),
        user: "v1/passphrase:SHA256:abc".to_string(),
    }
}

/// The **kind** the listing prints for a key: the last word of its line.
///
/// The listing is `  {key}{padding}{kind}`, so the kind is the last word of
/// the line the key is on — and the assertion is about **that word**, because
/// a key like `v1/passphrase:SHA256:abc` holds the word "passphrase" in its
/// own text.
fn the_kind_printed_for(out: &str, key: &str) -> String {
    let line = out
        .lines()
        .find(|l| l.contains(key))
        .unwrap_or_else(|| panic!("the key {key} is not listed:\n{out}"));
    line.split_whitespace()
        .last()
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------
// The names
// ---------------------------------------------------------------------------

/// The command was renamed to `secret` and the old names stayed as **visible
/// aliases** — a script that says `emt password ls` must keep working.
#[test]
fn the_old_name_still_works() {
    for name in ["secret", "password", "pw"] {
        let output = crate::test_profile::cli()
            .args([name, "--help"])
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts");
        assert_eq!(
            output.status.code(),
            Some(0),
            "`emt {name} --help` has to exit 0"
        );
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(!text.is_empty(), "`emt {name} --help` printed nothing");
        assert!(
            text.contains("ls") && text.contains("get"),
            "`emt {name} --help` has to list the subcommands:\n{text}"
        );
    }
}

/// The alias reaches the **same** command and not a copy of it: the help of
/// `password` is the help of `secret`.
#[test]
fn the_alias_is_the_same_command() {
    let help = |name: &str| {
        let output = crate::test_profile::cli()
            .args([name, "--help"])
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts");
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    assert_eq!(
        help("password"),
        help("secret"),
        "the alias must be the same command"
    );
}

// ---------------------------------------------------------------------------
// `ls`
// ---------------------------------------------------------------------------

/// The design: the **passphrase** keys live in the same store, and the shell
/// has to be able to see them — the keys only, never the values — **and to
/// tell them apart** from the passwords.
#[test]
fn secret_ls_lists_passphrase_keys_too() {
    let store = MemoryStore::new();
    let passphrase = a_passphrase_key();
    store
        .set(&passphrase, &Secret::new(MARKER))
        .expect("the passphrase is stored");

    let out = output_with_store(&ctx(), SecretAction::Ls { stdin: false }, &store);

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stdout.contains("v1/passphrase:SHA256:abc"),
        "the passphrase key has to be listed: {}",
        out.stdout
    );
    assert_eq!(
        the_kind_printed_for(&out.stdout, "v1/passphrase:SHA256:abc"),
        "passphrase",
        "the listing has to say which kind of secret the key holds:\n{}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(MARKER),
        "a value must never be printed: {}",
        out.stdout
    );
}

/// A **password** key says so too — and the two kinds are told apart by the
/// key's own prefix, not by a second store.
#[test]
fn a_password_key_is_listed_as_a_password() {
    let (store, key) = a_store_with_one_password();

    let out = output_with_store(&ctx(), SecretAction::Ls { stdin: false }, &store);

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        the_kind_printed_for(&out.stdout, &key.user),
        "password",
        "{}",
        out.stdout
    );
}

/// The two kinds are a **fact about the key**, and the fact is the prefix.
#[test]
fn the_kind_comes_from_the_key() {
    assert_eq!(Kind::of("v1/root@192.0.2.82:22"), Kind::Password);
    assert_eq!(Kind::of("v1/passphrase:SHA256:abc"), Kind::Passphrase);
}

/// **A value is never printed** — not in the human output, not in the JSON,
/// not on stderr and not in an error.
#[test]
fn no_value_is_ever_printed() {
    let store = MemoryStore::new();
    let key = SecretKey::ssh("192.0.2.82", 22, "root");
    store
        .set(&key, &Secret::new(MARKER))
        .expect("the secret is stored");
    store
        .set(&a_passphrase_key(), &Secret::new(MARKER))
        .expect("the passphrase is stored");

    let out = output_with_store(&ctx(), SecretAction::Ls { stdin: false }, &store);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(!out.stdout.contains(MARKER), "stdout: {}", out.stdout);
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);

    let mut c = ctx();
    c.json = true;
    let out = output_with_store(&c, SecretAction::Ls { stdin: false }, &store);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(!out.stdout.contains(MARKER), "stdout: {}", out.stdout);
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);
    // The JSON names the store and the keys — and the **passphrases** apart,
    // so a script can tell the two kinds without reading the key's text.
    let v: serde_json::Value = serde_json::from_str(&out.stdout).expect("valid JSON");
    assert_eq!(
        v["passphrases"]
            .as_array()
            .expect("an array of passphrase keys")
            .len(),
        1,
        "{v}"
    );
}

// ---------------------------------------------------------------------------
// `unlock`
// ---------------------------------------------------------------------------

/// `secret unlock` opens the store and says **which backend** it is: the OS
/// keyring, or the encrypted vault file.
#[test]
fn unlock_reports_the_backend() {
    for (backend, expected) in [
        (emuterra_secrets::backend::Backend::Keyring, "keyring"),
        (emuterra_secrets::backend::Backend::Vault, "vault"),
    ] {
        let selected = emuterra_cli::store::Selected {
            store: std::sync::Arc::new(MemoryStore::new()),
            backend,
            note: None,
        };
        let out = cmd_secret::output_with_selected(
            &ctx(),
            SecretAction::Unlock { stdin: false },
            &selected,
        );
        assert_eq!(out.code, 0, "stderr: {}", out.stderr);
        assert!(
            out.stdout.contains(expected),
            "the backend has to be named: {}",
            out.stdout
        );
        assert!(
            out.stdout.contains("unlocked"),
            "the command has to say that it opened the store: {}",
            out.stdout
        );
        // The **path** is the vault's, and it is printed only when the vault
        // **is** the store: a line that names a file the keyring does not use
        // sends a reader to the wrong place.
        if backend == emuterra_secrets::backend::Backend::Keyring {
            assert!(
                !out.stdout.contains("vault.dat"),
                "the keyring does not use a file: {}",
                out.stdout
            );
        }
    }
}

// ---------------------------------------------------------------------------
// `get`
// ---------------------------------------------------------------------------

/// The decision: the value is printed **only** with `--reveal`, it goes to
/// **stdout** and to **nowhere else** — not to stderr, not to a `Debug`, and
/// not to a JSON document.
#[test]
fn secret_get_prints_only_with_reveal_and_nowhere_else() {
    let (store, key) = a_store_with_one_password();

    // **Without** `--reveal`: nothing is printed, and the command says why.
    let out = get_with_store(&ctx(), &key.user, false, &store, false, None);
    assert_eq!(out.code, 2, "a usage fault: {}", out.stderr);
    assert!(out.value.is_none(), "no value may be revealed");
    assert!(out.stdout().is_empty(), "stdout: {}", out.stdout());
    assert!(out.stderr.contains("--reveal"), "{}", out.stderr);
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);

    // **With** `--reveal`: the value is on stdout, and nowhere else.
    let out = get_with_store(&ctx(), &key.user, true, &store, false, None);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert_eq!(
        out.stdout(),
        MARKER,
        "the value goes to stdout, and it is the value and nothing else"
    );
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);
    assert!(
        !format!("{out:?}").contains(MARKER),
        "the value must not be in a Debug: {out:?}"
    );
    assert!(
        !format!("{:?}", out.value).contains(MARKER),
        "and not in the Debug of the value itself"
    );
}

/// The warning goes to **stderr** and only when stdout is a **terminal**: a
/// program that reads the value does not need to be warned, and a person who
/// is looking at a terminal does.
#[test]
fn the_warning_is_only_for_a_terminal() {
    let (store, key) = a_store_with_one_password();

    let out = get_with_store(&ctx(), &key.user, true, &store, true, None);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stderr.contains("warning"),
        "a terminal has to be warned: {}",
        out.stderr
    );
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);

    let out = get_with_store(&ctx(), &key.user, true, &store, false, None);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        !out.stderr.contains("warning"),
        "a pipe does not need the warning: {}",
        out.stderr
    );
}

/// The **JSON** form never carries the value — so `--json` and `--reveal`
/// cannot be combined, and the command says why.
#[test]
fn the_json_form_never_carries_the_value() {
    let (store, key) = a_store_with_one_password();
    let mut c = ctx();
    c.json = true;

    let out = get_with_store(&c, &key.user, true, &store, false, None);

    assert_eq!(out.code, 2, "a usage fault: {}", out.stderr);
    assert!(out.value.is_none(), "no value may be revealed");
    assert!(out.stdout().is_empty(), "stdout: {}", out.stdout());
    assert!(!out.stderr.contains(MARKER), "stderr: {}", out.stderr);
}

/// A key that is not in the store is **not there** (exit 5) and not a fault
/// of the store.
#[test]
fn a_key_that_is_not_there_is_exit_5() {
    let store = MemoryStore::new();
    let out = get_with_store(&ctx(), "v1/root@192.0.2.82:22", true, &store, false, None);
    assert_eq!(out.code, 5, "nothing to get = 5: {}", out.stderr);
    assert!(out.value.is_none(), "no value may be revealed");
    assert!(out.stderr.contains("no saved secret"), "{}", out.stderr);
}

/// The refusals come **before** the store is asked: the command says "no"
/// without touching the keyring — and that is visible from the outside, with
/// the real store of the machine.
#[test]
fn the_refusals_never_touch_the_store() {
    for args in [
        vec!["secret", "get", "v1/root@192.0.2.82:22"],
        vec![
            "secret",
            "get",
            "--reveal",
            "--json",
            "v1/root@192.0.2.82:22",
        ],
    ] {
        let output = crate::test_profile::cli()
            .args(&args)
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts");
        assert_eq!(
            output.status.code(),
            Some(2),
            "`emt {}` has to refuse with exit 2",
            args.join(" ")
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        // A refusal with `--json` is the failure contract's one error object on
        // stdout; without it stdout is empty.
        if args.contains(&"--json") {
            let v: serde_json::Value = serde_json::from_str(&stdout).expect("one JSON object");
            assert_eq!(v["error"]["code"], 2, "stdout: {stdout}");
        } else {
            assert!(stdout.is_empty(), "stdout: {stdout}");
        }
        assert!(
            !stdout.contains(MARKER) && !stderr.contains(MARKER),
            "no value may be printed: {stdout} / {stderr}"
        );
    }
}

// Everything above answers a secret through a seam: a `MemoryStore` and a
// `Cursor`, because the test process's standard input is not a terminal and no
// test can arrange the real one. That seam proves the refusals and the reading;
// it can say nothing about the **echo**, because a pipe has none — which is
// exactly how `emt secret set` and the vault's master password came to be
// read with the terminal echoing the person's typing across the screen while
// `emt key …` and `askpass` were not.
//
// These tests arrange the terminal: a **pty** on Unix and the **ConPTY**
// pseudoconsole on Windows, both through `emuterra_ptyx::spawn`, and they read
// the terminal's own transcript. What is in that transcript is what a person
// watching the screen saw.
//
// | Test | Claim |
// |---|---|
// | [`the_secret_reader_turns_the_echo_off_at_a_real_terminal`] | the master password and the host password are read with the echo **off**, and the terminal is **found** by the transcript that does not hold them |
// | [`a_panic_unwinding_through_the_read_leaves_the_echo_back_on`] | the guard is held across the read, so a panic that unwinds through it still puts the terminal back |
// | [`the_reader_refuses_when_the_echo_cannot_be_turned_off`] | where the echo **cannot** be turned off the `Echo::Off` read is refused **before a byte is read** — and the named `Echo::Kept` exception still reads |
// | [`a_pipe_still_carries_the_password_and_the_master`] | a **pipe** is still the way a script answers, and the reader does not touch a mode a pipe does not have |

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::drive::{child_under_a_pty, drain_into, type_at, until_seen, wait_for, PATIENCE};

/// The vault's master password — made up here, typed twice because the vault is
/// new, and never echoed by anything under test.
const MASTER: &str = "MARKER-MASTER-451";

/// The password of the host, typed once, at the third question.
const HOST_PASSWORD: &str = "MARKER-HOST-451";

/// A line typed at the terminal where the echo is **supposed** to be on: before
/// the guarded reads it is the control that the transcript shows echoes at all,
/// and after them it is the proof the terminal was put back.
const TYPED_BEFORE: &str = "MARKER-TYPED-BEFORE-451";
const TYPED_AFTER: &str = "MARKER-TYPED-AFTER-451";

/// The value the refusal test offers the reader in the `Echo::Off` case. The
/// claim is that it is **never read**, so it must appear in no transcript —
/// and it cannot, because the helper prints the refusal and the read counts,
/// never the value.
const NEVER_TAKEN: &str = "MARKER-NEVER-TAKEN-451";

/// The value the same helper offers in the `Echo::Kept` case. The helper
/// prints only whether the answer came back the same, never the answer.
const KEPT_ANSWER: &str = "MARKER-KEPT-451";

/// The key the password is stored under: a `v1/…` key of RFC 5737's
/// documentation address, so the test needs no ssh config and no real host.
const KEY: &str = "v1/deploy@192.0.2.10:22";

/// The settings that make the **vault file** the store, in the test's own
/// directory — the real keyring is never asked and the person's vault is never
/// opened.
fn vault_settings(dir: &Path) -> PathBuf {
    let settings = dir.join("settings.toml");
    std::fs::write(&settings, "[secrets]\nbackend = \"vault\"\n")
        .expect("the settings are written");
    settings
}

/// The script the terminal child runs: a plain line read **before** the guarded
/// reads and another **after** them, around one `emt secret set`.
///
/// The paths are written into the file instead of passed as arguments because
/// the two shells quote differently, and nothing in it is a secret: the values
/// are only ever what the parent types at the terminal.
fn driver_script(dir: &Path, bin: &Path, settings: &Path, vault: &Path) -> PathBuf {
    let (name, body) = driver_script_text(bin, settings, vault);
    let path = dir.join(name);
    std::fs::write(&path, body).expect("the driver is written");
    path
}

#[cfg(unix)]
fn driver_script_text(bin: &Path, settings: &Path, vault: &Path) -> (&'static str, String) {
    let body = format!(
        "echo CTRL-BEFORE\nread a\necho READ-BEFORE\n'{}' --config '{}' --vault '{}' secret set {}\necho \"SET-DONE-$?\"\necho CTRL-AFTER\nread b\necho READ-AFTER\n",
        bin.display(),
        settings.display(),
        vault.display(),
        KEY,
    );
    ("drive.sh", body)
}

#[cfg(windows)]
fn driver_script_text(bin: &Path, settings: &Path, vault: &Path) -> (&'static str, String) {
    // `@echo off`, so that the transcript holds what the terminal echoed and not
    // the shell repeating its own commands back.
    let body = format!(
        "@echo off\r\necho CTRL-BEFORE\r\nset /p a=\r\necho READ-BEFORE\r\n\"{}\" --config \"{}\" --vault \"{}\" secret set {}\r\necho SET-DONE-%ERRORLEVEL%\r\necho CTRL-AFTER\r\nset /p b=\r\necho READ-AFTER\r\n",
        bin.display(),
        settings.display(),
        vault.display(),
        KEY,
    );
    ("drive.cmd", body)
}

/// The child that runs the script, under the pty.
#[cfg(unix)]
fn pty_command(script: &Path) -> emuterra_ptyx::PtyCommand {
    emuterra_ptyx::PtyCommand::new("sh")
        .arg(script)
        .env("EMUTERRA_PROFILE_DIR", crate::test_profile::profile_dir())
        .env("NO_COLOR", "1")
        .size(emuterra_ptyx::PtySize::new(80, 24))
}

/// The Windows half: `cmd.exe` with the script of the test's own.
#[cfg(windows)]
fn pty_command(script: &Path) -> emuterra_ptyx::PtyCommand {
    emuterra_ptyx::PtyCommand::new("cmd.exe")
        .args(["/c", &script.display().to_string()])
        .env("EMUTERRA_PROFILE_DIR", crate::test_profile::profile_dir())
        .env("NO_COLOR", "1")
        .size(emuterra_ptyx::PtySize::new(80, 24))
}

/// The value the vault holds for [`KEY`], read back through a **pipe**: the
/// master password on standard input with `--stdin`, the value on standard
/// output with `--reveal`.
///
/// This is the positive control of the terminal test. A read that hid the
/// typing and lost the answer would pass "nothing was echoed", so the claim is
/// finished only when the value that was typed in the dark is the value that
/// comes back out of the store.
fn the_stored_value(settings: &Path, vault: &Path) -> String {
    let mut child = crate::test_profile::cli()
        .args([
            "--config",
            &settings.display().to_string(),
            "--vault",
            &vault.display().to_string(),
            "secret",
            "get",
            KEY,
            "--reveal",
            "--stdin",
        ])
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    child
        .stdin
        .take()
        .expect("the pipe")
        .write_all(format!("{MASTER}\n").as_bytes())
        .expect("the master password is piped");
    let out = child.wait_with_output().expect("emuterra finishes");
    assert_eq!(
        out.status.code(),
        Some(0),
        "`secret get` reads the vault back: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// `emt secret set` and the vault's master password are read with the
/// terminal's echo turned off, and the terminal is put back after.
#[test]
fn the_secret_reader_turns_the_echo_off_at_a_real_terminal() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = vault_settings(dir.path());
    let vault = dir.path().join("vault.dat");
    let script = driver_script(
        dir.path(),
        Path::new(env!("CARGO_BIN_EXE_emt")),
        &settings,
        &vault,
    );
    let mut pair =
        emuterra_ptyx::spawn(&pty_command(&script)).expect("the shell starts under a pty");
    let mut seen = String::new();

    // **The control first.** A terminal that echoes nothing at all would make
    // every claim below true for the wrong reason, so the first line typed here
    // is one that has to come back: it is typed at the shell's own `read`, with
    // nothing of the program's under test in the way.
    until_seen(&mut seen, &mut *pair.master, "CTRL-BEFORE", PATIENCE);
    type_at(&mut *pair.master, TYPED_BEFORE);
    until_seen(&mut seen, &mut *pair.master, "READ-BEFORE", PATIENCE);
    assert!(
        seen.contains(TYPED_BEFORE),
        "the control: this terminal echoes what is typed at it, or the test \
         proves nothing:\n{seen}"
    );

    // The three questions the reader asks — the master password of a vault that
    // is being created, its confirmation, and the password of the host. Each is
    // answered **after** its question is on the screen, which is where a person
    // would see it: the echo is off from here to the answer.
    for (asked, answer) in [
        ("New master password: ", MASTER),
        ("Master password again: ", MASTER),
        ("Password for ", HOST_PASSWORD),
    ] {
        until_seen(&mut seen, &mut *pair.master, asked, PATIENCE);
        type_at(&mut *pair.master, answer);
    }
    assert!(
        seen.contains("Password for v1/deploy@192.0.2.10:22: "),
        "the question names the **key** the password is for:\n{seen}"
    );

    // The command ended, and it ended **well**: a non-zero code would mean the
    // values were never read, and the transcript would be silent about a secret
    // that nobody typed in.
    until_seen(&mut seen, &mut *pair.master, "SET-DONE-", PATIENCE);
    assert!(
        seen.contains("SET-DONE-0"),
        "`secret set` saved the password that was typed in the dark:\n{seen}"
    );

    // **The terminal is left working.** The next line is typed at the shell's
    // second `read`, after the guarded reads and their guard are gone: the
    // terminal echoes it, which is the mode put back.
    until_seen(&mut seen, &mut *pair.master, "CTRL-AFTER", PATIENCE);
    type_at(&mut *pair.master, TYPED_AFTER);
    until_seen(&mut seen, &mut *pair.master, "READ-AFTER", PATIENCE);
    assert!(
        seen.contains(TYPED_AFTER),
        "the echo came back with the guard: a terminal with no echo is a \
         terminal nobody can type in:\n{seen}"
    );

    // The end of the transcript, in case an echo arrives after the last needle.
    drain_into(&mut seen, &mut *pair.master, Duration::from_millis(500));
    wait_for(&mut pair.child, PATIENCE);
    drop(pair);

    // **The claim of the row**: neither secret crossed the screen.
    assert!(
        !seen.contains(MASTER) && !seen.contains(HOST_PASSWORD),
        "a secret typed at a terminal must not be echoed back into its own \
         scrollback:\n{seen}"
    );

    // And the value that was typed invisibly is the value the store holds.
    assert_eq!(
        the_stored_value(&settings, &vault),
        HOST_PASSWORD,
        "the read that hid the typing still read the answer"
    );
    assert!(
        !std::fs::read(&vault)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(HOST_PASSWORD)),
        "and the vault file does not hold the password in the clear"
    );
}

/// The other half of the guard's rule: it is held **across** the read, so every
/// way out of the read puts the terminal back — the answer, the refusal, a read
/// error, and a panic that unwinds through it.
///
/// The panic is raised inside the reader's own `read` call, in a child process
/// that has the terminal, and the answer is read out of the same terminal after
/// the panic: a line typed at it now is echoed, so the mode came back with the
/// guard.
#[test]
fn a_panic_unwinding_through_the_read_leaves_the_echo_back_on() {
    let mut pair = child_under_a_pty(
        "secret::the_panic_helper_takes_the_terminal",
        "EMUTERRA_TEST_PANIC_HELPER",
    );

    let mut seen = String::new();
    until_seen(&mut seen, &mut *pair.master, "HELPER-TYPE-NOW", PATIENCE);
    assert!(
        seen.contains("HELPER-TTY-yes"),
        "the helper's standard input really is a terminal it can turn the echo \
         off on:\n{seen}"
    );
    type_at(&mut *pair.master, TYPED_AFTER);
    until_seen(&mut seen, &mut *pair.master, "HELPER-READ", PATIENCE);
    assert!(
        seen.contains(TYPED_AFTER),
        "the panic unwound through the guarded read and the terminal was still \
         put back:\n{seen}"
    );
    assert!(
        seen.contains("HELPER-PANICKED-true"),
        "and the read did end in a panic and not in an answer:\n{seen}"
    );

    let status = wait_for(&mut pair.child, PATIENCE);
    assert!(status.success(), "the helper ended cleanly: {seen}");
    drop(pair);
}

/// The child half of [`a_panic_unwinding_through_the_read_leaves_the_echo_back_on`],
/// run **by name** under a pty and only when the parent says so: it takes the
/// terminal, and a test that takes the standard input of the process cannot sit
/// in a binary beside the others.
#[test]
#[ignore = "the child half of the unwind test: it reads the real standard input"]
fn the_panic_helper_takes_the_terminal() {
    if std::env::var_os("EMUTERRA_TEST_PANIC_HELPER").is_none() {
        // Nobody arranged a terminal. There is nothing to prove and no line to
        // wait for: say so and end.
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    // Is this a terminal the echo can be turned off on? The guard says so, and
    // the helper refuses to be the proof of a claim it cannot see.
    match emuterra_ptyx::terminal::EchoOff::new() {
        Ok(guard) if guard.changed() => {
            println!("HELPER-TTY-yes");
        }
        Ok(_) => {
            println!("HELPER-TTY-no");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
        Err(why) => {
            println!("HELPER-TTY-no {why}");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
    }
    std::io::stdout().flush().expect("the line is written");

    // The read, with a reader that panics **inside** it: the guard the reader
    // holds is unwound through, and nothing here drops it by hand.
    struct APanickingRead;
    impl std::io::Read for APanickingRead {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            panic!("the reader fell over while the terminal's echo was off")
        }
    }
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        emuterra_cli::store::read_a_secret(&mut APanickingRead, false, true, "password")
    }))
    .is_err();
    println!("HELPER-PANICKED-{panicked}");
    println!("HELPER-TYPE-NOW");
    std::io::stdout().flush().expect("the line is written");

    // One line, read the plain way — **no** guard. What the terminal does with it
    // is the answer: echoed means the mode came back with the unwound guard.
    use std::io::Read as _;
    let mut byte = [0u8; 1];
    let mut taken = 0usize;
    while std::io::stdin().read(&mut byte).unwrap_or(0) == 1 {
        if byte[0] == b'\n' || byte[0] == b'\r' {
            break;
        }
        taken += 1;
    }
    println!("HELPER-READ-{taken}");
    std::io::stdout().flush().expect("the line is written");
    assert!(
        panicked,
        "the panic has to have come through the guarded read"
    );
}

/// The reader now refuses **before a byte is read**, and the refusal is a
/// sanitized sentence: nothing was read, so nothing can be in it.
///
/// The child's standard input is a **pipe**, and a pipe has no echo to turn off:
/// with the caller saying "terminal", `EchoOff::new` fails there on **both**
/// platforms (`tcgetattr` answers `ENOTTY`, `GetConsoleMode` fails) — the
/// deterministic stand-in for the console whose mode change is refused. The child
/// says the premise out loud before it uses it.
#[test]
fn the_reader_refuses_when_the_echo_cannot_be_turned_off() {
    let out = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "secret::the_refusal_helper_takes_a_pipe",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("EMUTERRA_TEST_REFUSAL_HELPER", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the helper starts")
        .wait_with_output()
        .expect("the helper finishes");
    let transcript = String::from_utf8_lossy(&out.stdout);

    assert!(
        transcript.contains("GUARD-FAILS-yes"),
        "the premise: this child's standard input is a pipe, and the guard \
         cannot hide typing on one:\n{transcript}"
    );
    assert!(
        transcript.contains("OFF-REFUSED-yes"),
        "the `Echo::Off` read refused instead of typing the answer in the \
         clear:\n{transcript}"
    );
    assert!(
        transcript.contains("OFF-READS-0"),
        "and it refused **before** taking a byte — the reader never touched \
         the answer:\n{transcript}"
    );
    assert!(
        transcript.contains("OFF-WHY-CLEAN-true") && transcript.contains("OFF-WHY-SAYS-true"),
        "the refusal is sanitized (it holds none of the value) and it says the \
         truth (nothing was read):\n{transcript}"
    );
    assert!(
        !transcript.contains(NEVER_TAKEN),
        "the value the refused read was offered appears nowhere in the \
         transcript:\n{transcript}"
    );
    assert!(
        transcript.contains("KEPT-READ-anyway"),
        "the deliberate `Echo::Kept` exception is untouched: it reads on the \
         terminal it was told to leave alone:\n{transcript}"
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "the helper ended cleanly:\n{transcript}"
    );
}

/// The child half of [`the_reader_refuses_when_the_echo_cannot_be_turned_off`],
/// run **by name** and only when the parent says so, with its standard input on
/// a **pipe**: the half is the proof of a guard that cannot be turned off, and a
/// test that misreported its own terminal could not sit in a binary beside the
/// others.
#[test]
#[ignore = "the child half of the refusal test: it needs its standard input on a pipe"]
fn the_refusal_helper_takes_a_pipe() {
    if std::env::var_os("EMUTERRA_TEST_REFUSAL_HELPER").is_none() {
        // Nobody arranged the pipe. There is nothing to prove and no line to
        // wait for: say so and end.
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    // **The premise first.** The parent gave this process a pipe on standard
    // input, and a pipe has no echo the guard could turn off: `EchoOff::new`
    // **must** fail here. If it does not, the helper is not the proof of the
    // refusal — it says so and ends, rather than refusing a read the guard
    // actually covered.
    if emuterra_ptyx::terminal::EchoOff::new().is_ok() {
        println!("GUARD-FAILS-no");
        std::io::stdout().flush().expect("the line is written");
        std::process::exit(7);
    }
    println!("GUARD-FAILS-yes");
    std::io::stdout().flush().expect("the line is written");

    // A reader that **counts** its calls: "refused before reading" is an
    // invisible claim unless something sees the reads, and a counter is that.
    // The bytes it carries are the value — which the `Echo::Off` case must
    // never consume, and the `Echo::Kept` case must return whole.
    struct ACountedSource {
        bytes: &'static [u8],
        at: usize,
        reads: usize,
    }
    impl std::io::Read for ACountedSource {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            if self.at >= self.bytes.len() {
                return Ok(0);
            }
            // One byte per call, the way the terminal's reader takes them.
            buf[0] = self.bytes[self.at];
            self.at += 1;
            Ok(1)
        }
    }

    // **The protected read, on a terminal that will not hide**: refused, and
    // refused with nothing read. `is_terminal` is the caller's claim about its
    // own standard input — what `stdin_is_a_terminal` answers for every
    // command that reaches this reader.
    let mut off = ACountedSource {
        bytes: NEVER_TAKEN.as_bytes(),
        at: 0,
        reads: 0,
    };
    let why = match emuterra_cli::store::read_a_secret(&mut off, false, true, "password") {
        Ok(_) => {
            println!("OFF-REFUSED-no");
            println!("OFF-READS-{}", off.reads);
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
        Err(why) => why,
    };
    println!("OFF-REFUSED-yes");
    println!("OFF-READS-{}", off.reads);
    // The message the person sees: sanitized — none of the value in it, for
    // none of the value was read — and honest about the nothing.
    let clean = !why.contains(NEVER_TAKEN);
    let says = why.contains("nothing was read");
    println!("OFF-WHY-CLEAN-{clean}");
    println!("OFF-WHY-SAYS-{says}");
    // The refusal is shown on the helper's own standard **error**, where the
    // person would see it; the value cannot follow it, because there is no
    // value to follow.
    eprintln!("the refusal the person sees: {why}");
    std::io::stdout().flush().expect("the line is written");
    assert!(
        clean && says,
        "the refusal is not the honest sentence: {why}"
    );

    // **The exception, named and scoped**: `Echo::Kept` never asks the
    // terminal for anything, so the same terminal that cannot hide still gets
    // its answer read — the keyboard-interactive prompt the server said to
    // echo is a contract, not a defect.
    let mut kept = ACountedSource {
        bytes: KEPT_ANSWER.as_bytes(),
        at: 0,
        reads: 0,
    };
    match emuterra_cli::store::read_a_secret_with_echo(
        &mut kept,
        false,
        true,
        "password",
        "--stdin",
        emuterra_cli::store::Echo::Kept,
    ) {
        Ok(value) if value == KEPT_ANSWER => {
            println!("KEPT-READ-anyway");
        }
        Ok(_) => {
            println!("KEPT-READ-wrong-value");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
        Err(why) => {
            eprintln!("the kept read refused: {why}");
            println!("KEPT-READ-refused");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
    }
    std::io::stdout().flush().expect("the line is written");
}

/// The **pipe** is untouched by the guard: `--stdin` is the one way a script
/// answers, a pipe has no echo to turn off, and the reader does not try.
#[test]
fn a_pipe_still_carries_the_password_and_the_master() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = vault_settings(dir.path());
    let vault = dir.path().join("vault.dat");

    let mut child = crate::test_profile::cli()
        .args([
            "--config",
            &settings.display().to_string(),
            "--vault",
            &vault.display().to_string(),
            "secret",
            "set",
            KEY,
            "--stdin",
        ])
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    child
        .stdin
        .take()
        .expect("the pipe")
        .write_all(format!("{MASTER}\n{MASTER}\n{HOST_PASSWORD}\n").as_bytes())
        .expect("the three lines are piped");
    let out = child.wait_with_output().expect("emuterra finishes");
    assert_eq!(
        out.status.code(),
        Some(0),
        "a script that says `--stdin` is answered: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(the_stored_value(&settings, &vault), HOST_PASSWORD);
}
