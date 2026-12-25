//! `emt password` — the credential store, from the shell.
//!
//! ## The old names still work
//!
//! The command was renamed to **`secret`** and the old names — `password` and
//! `pw` — stayed as **visible aliases**. This file is the proof: it uses the old
//! **module** (`cmd_password`) and the old **action** (`PasswordAction`), and it
//! runs the old **command** — and all three still work. The new names have their
//! own file, `tests/secret.rs`.
//!
//! ## What is proved here
//!
//! 1. **A value is never printed.** The store holds `MARKER-SECRET-123` and
//!    neither the human output nor the JSON carries it — on stdout, on stderr,
//!    in an error message. The store's `list()` returns **keys**, and the
//!    command never asks for a value at all.
//! 2. **`rm`** removes the entry of an alias and says which one.
//! 3. **`rm`** of a key that is not there exits **5** and says so.
//!
//! ## The store
//!
//! A `MemoryStore`, never the real keyring: the real one is a side effect on the
//! user's machine, and a test that wrote a secret into it would be a test that
//! changes the world. The **product's** store is the OS keychain
//! (`emuterra_core::password::product_store`), and the command is what the
//! window would see.

#![cfg(feature = "trust")]

use std::path::Path;

use emuterra_cli::cmd_password::{output_with_store, output_with_store_reading};
use emuterra_cli::{Ctx, PasswordAction};
use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

use crate::drive::{child_under_a_pty, until_seen, wait_for, PATIENCE};

/// The secret every test puts in the store. It must never appear in any output.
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

#[test]
fn ls_prints_the_keys_and_never_a_value() {
    let (store, key) = a_store_with_one_password();

    let out = output_with_store(&ctx(), PasswordAction::Ls { stdin: false }, &store);

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stdout.contains(&key.user),
        "the key has to be listed: {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(MARKER),
        "a value must never be printed: {}",
        out.stdout
    );
    assert!(
        !out.stderr.contains(MARKER),
        "a value must never be printed: {}",
        out.stderr
    );
}

/// The design: the **passphrase** keys live in the same store, and the
/// shell has to be able to see and take them back — the keys only, never
/// the values.
#[test]
fn ls_lists_the_passphrase_keys_and_rm_removes_one() {
    let store = MemoryStore::new();
    let key = SecretKey {
        service: emuterra_secrets::SERVICE_SSH.to_string(),
        user: "v1/passphrase:SHA256:abc".to_string(),
    };
    store
        .set(&key, &Secret::new(MARKER))
        .expect("the passphrase is stored");

    let out = output_with_store(&ctx(), PasswordAction::Ls { stdin: false }, &store);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stdout.contains("v1/passphrase:SHA256:abc"),
        "the passphrase key has to be listed: {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains(MARKER),
        "a value must never be printed: {}",
        out.stdout
    );

    let out = output_with_store(
        &ctx(),
        PasswordAction::Rm {
            target: "v1/passphrase:SHA256:abc".to_string(),
            stdin: false,
        },
        &store,
    );
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        store.list().expect("the list of the store").is_empty(),
        "the passphrase was not removed"
    );
}

#[test]
fn ls_json_prints_the_keys_and_never_a_value() {
    let (store, key) = a_store_with_one_password();
    let mut c = ctx();
    c.json = true;

    let out = output_with_store(&c, PasswordAction::Ls { stdin: false }, &store);

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let v: serde_json::Value = serde_json::from_str(&out.stdout).expect("valid JSON");
    let keys = v["keys"].as_array().expect("an array of keys");
    assert_eq!(keys.len(), 1, "{v}");
    assert_eq!(keys[0], key.user);
    assert!(
        !out.stdout.contains(MARKER),
        "a value must never be printed: {}",
        out.stdout
    );
    assert!(v.get("store").is_some(), "the store names itself: {v}");
}

#[test]
fn ls_of_an_empty_store_says_so_and_exits_zero() {
    let store = MemoryStore::new();
    let out = output_with_store(&ctx(), PasswordAction::Ls { stdin: false }, &store);
    assert_eq!(out.code, 0, "an empty store is not a fault: {}", out.stderr);
    assert!(out.stdout.contains("No saved secrets"), "{}", out.stdout);
}

#[test]
fn rm_removes_the_entry_of_an_alias_and_says_which_one() {
    let (store, key) = a_store_with_one_password();
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web\n    HostName 192.0.2.82\n    User root\n",
    )
    .expect("the config is written");

    let mut c = ctx();
    c.ssh_config = Some(config);

    let out = output_with_store(
        &c,
        PasswordAction::Rm {
            stdin: false,
            target: "web".into(),
        },
        &store,
    );

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        out.stdout.contains(&key.user),
        "the removed key has to be named: {}",
        out.stdout
    );
    assert!(
        store.get(&key).expect("the store answers").is_none(),
        "the entry must be gone"
    );
    assert!(
        !out.stdout.contains(MARKER) && !out.stderr.contains(MARKER),
        "a value must never be printed: {} / {}",
        out.stdout,
        out.stderr
    );
}

#[test]
fn rm_accepts_the_key_itself() {
    let (store, key) = a_store_with_one_password();

    let out = output_with_store(
        &ctx(),
        PasswordAction::Rm {
            stdin: false,
            target: key.user.clone(),
        },
        &store,
    );

    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(
        store.get(&key).expect("the store answers").is_none(),
        "the entry must be gone"
    );
}

#[test]
fn rm_of_a_key_that_is_not_there_exits_5() {
    let store = MemoryStore::new();
    let out = output_with_store(
        &ctx(),
        PasswordAction::Rm {
            stdin: false,
            target: "v1/root@192.0.2.82:22".into(),
        },
        &store,
    );
    assert_eq!(out.code, 5, "nothing to remove = 5: {}", out.stdout);
    assert!(
        out.stderr.contains("no saved secret"),
        "the message says what happened: {}",
        out.stderr
    );
}

#[test]
fn every_subcommand_has_a_help_and_exits_zero() {
    for args in [
        vec!["password", "--help"],
        vec!["password", "ls", "--help"],
        vec!["password", "rm", "--help"],
    ] {
        let output = crate::test_profile::cli()
            .args(&args)
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts");
        assert_eq!(
            output.status.code(),
            Some(0),
            "`emt {}` has to exit 0",
            args.join(" ")
        );
        assert!(
            !output.stdout.is_empty(),
            "`emt {}` printed nothing",
            args.join(" ")
        );
    }
}

/// The binary's source: `main.rs` and, after it, the files of `main/` in name
/// order.
fn binary_source(src: &std::path::Path) -> String {
    let mut text = std::fs::read_to_string(src.join("main.rs")).expect("main.rs is readable");
    let mut parts: Vec<_> = std::fs::read_dir(src.join("main"))
        .expect("the binary's modules are readable")
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    parts.sort();
    for part in parts {
        text.push('\n');
        text.push_str(&std::fs::read_to_string(part).expect("a module is readable"));
    }
    text
}

/// The store the command uses in the **product** is **chosen** by
/// `secrets.backend`, and the window uses the same one. The claim is about the
/// code, not about the machine: this test reads the shipped sources.
///
/// The change: the store used to be the OS keyring **always**, and the
/// constructor was `product_store()`. It is now `selected_store()`, because a
/// machine without a keyring (a headless Linux) has to be able to use the vault
/// file instead — and a store that is built in two places is still two stores.
#[test]
fn the_product_store_is_built_in_one_place() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let core = std::fs::read_to_string(root.join("crates/emuterra-core/src/password.rs"))
        .expect("the password module is readable");
    assert!(
        core.contains("pub fn selected_store("),
        "the product's store is built in `emuterra-core`"
    );
    assert!(
        core.contains("backend::open_store_remembering("),
        "and it is built by the one function that knows about both backends \
         "
    );
    let ui = binary_source(&root.join("crates/emuterra-ui/src"));
    assert!(
        ui.contains("selected_store("),
        "the window uses that one constructor: a second store would be a second store"
    );
    assert!(
        !ui.contains("KeyringStore::new"),
        "the window must not build the store itself: two places that say what the \
         product's store is are two stores"
    );
    let cli = std::fs::read_to_string(root.join("crates/emuterra-cli/src/store.rs"))
        .expect("the CLI's store module is readable");
    assert!(
        cli.contains("selected_store("),
        "and so does the CLI — the same function, the same store"
    );
}

// ---------------------------------------------------------------------------
// `password set`
// ---------------------------------------------------------------------------

/// The action of a `set`, for the tests below.
fn set(target: &str, stdin: bool) -> PasswordAction {
    PasswordAction::Set {
        target: target.to_string(),
        stdin,
    }
}

/// A context whose config has one host, `web`.
fn ctx_with_a_host(dir: &tempfile::TempDir) -> Ctx {
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web\n    HostName 192.0.2.82\n    User root\n",
    )
    .expect("the config is written");
    Ctx {
        json: false,
        ssh_config: Some(config),
        settings_path: None,
        bookmarks_path: None,
        vault_path: None,
        ..Default::default()
    }
}

#[test]
fn set_refuses_a_pipe_unless_the_person_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ctx_with_a_host(&dir);
    let store = MemoryStore::new();
    let mut input = std::io::Cursor::new(b"hunter2\n".to_vec());

    // The input is **not** a terminal: the reading is refused.
    let out = output_with_store_reading(&ctx, set("web", false), &store, &mut input, false);
    assert_eq!(out.code, 2, "a usage fault: {}", out.stderr);
    assert!(
        out.stderr.contains("--stdin"),
        "the message has to say what to do: {}",
        out.stderr
    );
    assert!(
        !out.stderr.contains("hunter2"),
        "a password must never be printed: {}",
        out.stderr
    );
}

#[test]
fn set_reads_the_password_from_the_pipe_when_it_is_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ctx_with_a_host(&dir);
    let store = MemoryStore::new();
    let mut input = std::io::Cursor::new(b"hunter2\n".to_vec());

    let out = output_with_store_reading(&ctx, set("web", true), &store, &mut input, false);
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let key = SecretKey::ssh("192.0.2.82", 22, "root");
    assert_eq!(
        store
            .get(&key)
            .expect("the read")
            .expect("the value")
            .expose(),
        "hunter2"
    );
    assert!(
        !out.stdout.contains("hunter2"),
        "a password must never be printed: {}",
        out.stdout
    );
    assert!(out.stdout.contains(&key.user), "{}", out.stdout);
}

/// The terminal route of `password set` reads the value and stores it —
/// **on a real terminal**.
#[test]
fn set_reads_the_password_from_a_terminal() {
    let mut pair = child_under_a_pty(
        "password::the_set_helper_takes_a_terminal",
        "EMUTERRA_TEST_SET_HELPER",
    );
    let mut seen = String::new();
    until_seen(&mut seen, &mut *pair.master, "PW-DONE", PATIENCE);
    assert!(
        seen.contains("PW-TTY-yes"),
        "the helper's standard input really is a terminal the reader can turn \
         the echo off on — the claim the in-process seam could not keep:\n{seen}"
    );
    assert!(
        seen.contains("Password for v1/root@192.0.2.82:22: "),
        "the question is said at the real terminal before the dark read:\n{seen}"
    );
    assert!(
        seen.contains("PW-CODE-0"),
        "the terminal route ended well:\n{seen}"
    );
    assert!(
        seen.contains("PW-STORED-true"),
        "and the value the guarded read read is the value the store holds:\n{seen}"
    );
    assert!(
        !seen.contains("hunter2"),
        "the password crossed no console on its way into the store:\n{seen}"
    );
    let status = wait_for(&mut pair.child, PATIENCE);
    assert!(status.success(), "the helper ended cleanly:\n{seen}");
    drop(pair);
}

/// In the product the claim comes from `stdin_is_a_terminal()`, so a refusal
/// there is a real console that would not hide the typing.
///
/// ## Why the refusal runs in a child
///
/// Because the guard that hides the typing is taken on the **process's own**
/// standard input, and the process's standard input is a **console** when a
/// developer runs the suite in a terminal. There the guard *succeeds* — the
/// console can hide the typing — and the refusal the test claims does not
/// happen: the answer is "0" instead of "2", and the claim is a fact about
/// the machine the test runs on.
///
/// The child reads from a **pipe**: a pipe cannot hide the typing, the guard
/// refuses it, and the refusal is the same on every machine — which is what
/// the claim is about.
#[test]
fn set_refuses_a_terminal_that_will_not_hide_the_typing() {
    let child = crate::drive::child_with_a_pipe(
        "password::the_refused_set_helper",
        "EMUTERRA_PASSWORD_HELPER",
        &[],
    );
    let output = child.wait_with_output().expect("the child ends");
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("CODE-2"),
        "a refusal at the command: {text}{errors}"
    );
    assert!(
        text.contains("SAID-nothing was read"),
        "the message says what happened: {text}{errors}"
    );
    assert!(
        text.contains("STORED-false"),
        "the refused read stored nothing: {text}{errors}"
    );
    assert!(
        !text.contains("hunter2") && !errors.contains("hunter2"),
        "the value is in neither stream: {text}{errors}"
    );
}

/// The child half of [`set_refuses_a_terminal_that_will_not_hide_the_typing`],
/// run **by name** with a **pipe** on its standard input.
///
/// The claim it makes is the same one the other half of the pair makes with
/// the **terminal**: the reader takes the guard on the process's standard
/// input, and a pipe cannot hide the typing — so the read is refused before
/// a byte is taken, and the store is untouched.
#[test]
#[ignore = "the child half of the refused-set test: it reads the standard input"]
fn the_refused_set_helper() {
    if std::env::var_os("EMUTERRA_PASSWORD_HELPER").is_none() {
        // Nobody arranged the run. There is nothing to prove and no line to
        // wait for: say so and end.
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let ctx = ctx_with_a_host(&dir);
    let store = MemoryStore::new();
    let mut input = std::io::Cursor::new(b"hunter2\n".to_vec());

    let out = output_with_store_reading(&ctx, set("web", false), &store, &mut input, true);
    println!("CODE-{}", out.code);
    if out.stderr.contains("nothing was read") {
        println!("SAID-nothing was read");
    }
    let stored = store
        .get(&SecretKey::ssh("192.0.2.82", 22, "root"))
        .expect("the read")
        .is_some();
    println!("STORED-{stored}");
    println!("PASSWORD-DONE");
    use std::io::Write as _;
    std::io::stdout().flush().expect("the lines are written");
}

/// The child half of [`set_reads_the_password_from_a_terminal`], run **by
/// name** under a pty and only when the parent says so: a test that takes the
/// terminal cannot sit in a binary beside the others — the rule the refusal
/// and panic halves in `secret.rs` keep as well.
#[test]
#[ignore = "the child half of the set test: it reads and guards the real standard input"]
fn the_set_helper_takes_a_terminal() {
    use std::io::Write as _;
    if std::env::var_os("EMUTERRA_TEST_SET_HELPER").is_none() {
        // Nobody arranged a terminal. There is nothing to prove and no line to
        // wait for: say so and end.
        eprintln!("the helper runs only as the child of its own test");
        return;
    }
    // **The premise**: this child has a terminal the echo can be turned off
    // on. The guard is dropped before the read — the **reader** makes its own,
    // and that is the half under proof.
    match emuterra_ptyx::terminal::EchoOff::new() {
        Ok(guard) if guard.changed() => {
            println!("PW-TTY-yes");
        }
        Ok(_) => {
            println!("PW-TTY-no");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
        Err(why) => {
            println!("PW-TTY-no {why}");
            std::io::stdout().flush().expect("the line is written");
            std::process::exit(7);
        }
    }
    std::io::stdout().flush().expect("the line is written");

    let dir = tempfile::tempdir().unwrap();
    let ctx = ctx_with_a_host(&dir);
    let store = MemoryStore::new();
    let mut input = std::io::Cursor::new(b"hunter2\n".to_vec());
    let out = output_with_store_reading(&ctx, set("web", false), &store, &mut input, true);
    let stored = store
        .get(&SecretKey::ssh("192.0.2.82", 22, "root"))
        .expect("the read")
        .is_some_and(|secret| secret.expose() == "hunter2");
    println!("PW-CODE-{}", out.code);
    println!("PW-STORED-{stored}");
    println!("PW-DONE");
    std::io::stdout().flush().expect("the lines are written");
}

#[test]
fn set_refuses_an_empty_password() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = ctx_with_a_host(&dir);
    let store = MemoryStore::new();
    let mut input = std::io::Cursor::new(b"\n".to_vec());

    let out = output_with_store_reading(&ctx, set("web", true), &store, &mut input, false);
    assert_eq!(out.code, 2, "a usage fault: {}", out.stderr);
    assert!(out.stderr.contains("empty"), "{}", out.stderr);
}

/// **Every commit of a password outcome in the command line says its report.**
///
/// The rule is checked on the **source**, for the reason `profile.rs`'s
/// `every_settings_read_in_the_cli_goes_through_one_loader` gives: the defect it
/// guards against is a *site that is added later* — a new command that calls
/// `PasswordOutcome::connected()` and prints nothing.
///
/// The shared sentence is `emuterra_cli::say_password_reports`.
#[test]
fn every_password_commit_in_the_command_line_says_its_report() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    collect_rs(&src, &mut files);
    assert!(
        !files.is_empty(),
        "the scan found no source file at all: the check would pass without looking"
    );

    let mut silent: Vec<String> = Vec::new();
    let mut commits = 0usize;
    for file in &files {
        let text = std::fs::read_to_string(file).expect("the source is readable");
        // The **code** lines only: prose about `connected()` is not a commit.
        let commits_here: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//"))
            .filter(|line| line.contains(".connected()"))
            .collect();
        if commits_here.is_empty() {
            continue;
        }
        commits += commits_here.len();
        if !text
            .lines()
            .map(str::trim)
            .any(|line| !line.starts_with("//") && line.contains("say_password_reports"))
        {
            silent.push(
                file.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
                    .to_string(),
            );
        }
    }
    assert!(
        commits > 0,
        "the scan found no password commit in the command line at all, so the check \
         would pass without looking"
    );
    assert!(
        silent.is_empty(),
        "a commit that stores a password and says nothing: {:?} — call \
         `crate::say_password_reports` with what `connected()` returned",
        silent
    );
}

/// The **tunnels'** command says the verdict too.
///
/// ## Why this is a separate guard
///
/// Because the tunnels' connection is opened on the **tunnels' own worker**
/// — not by the command that asked for the tunnel — so the guard above cannot
/// see it: `cmd_tunnel.rs` never calls `connected()` itself, and a scan that
/// looks for that call would pass without looking at the tunnels at all.
///
/// The claim is the same one: a store that refused the write must reach the
/// person who ticked *Remember the password*, and the command line's half is
/// `crate::say_password_reports` on standard error.
#[test]
fn the_tunnel_command_says_the_tunnels_password_verdict() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/cmd_tunnel.rs");
    let text = std::fs::read_to_string(&source).expect("the source is readable");
    assert!(
        text.lines()
            .map(str::trim)
            .any(|line| !line.starts_with("//") && line.contains("say_password_reports")),
        "the tunnels' command keeps the verdict to itself: the store's refusal must \
         reach the person who ticked *Remember the password*"
    );
}

/// The `.rs` files under `dir`, sorted — the same walk `profile.rs` uses.
fn collect_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let entries = std::fs::read_dir(dir).expect("the source tree is readable");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    out.sort();
}
