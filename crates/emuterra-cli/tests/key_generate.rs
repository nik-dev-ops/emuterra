//! `emt key generate` — the shell's half of the key-generation dialog.
//!
//! ## What is under test
//!
//! The **command**: the exit codes, the pair it writes, the fingerprint it
//! prints, and the passphrase's **three refusals** — the same three
//! `emt password set` refuses, through the same reader.
//!
//! ## The fixture
//!
//! **Temporary directories only.** A key is written into a directory the test
//! owns and removes; nothing is written into the person's own `~/.ssh`, and
//! no host is contacted — the command makes a key on this machine and nothing
//! else.
//!
//! ## The passphrase
//!
//! The marker `MARKER-SECRET-123` is the passphrase in the tests that need
//! one, and **no output may carry it**.

#![cfg(feature = "trust")]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use emuterra_cli::{cmd_key, Ctx, KeyAction, Output, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};

use crate::drive::{drain_into, type_at, until_seen, wait_for, PATIENCE};

/// The passphrase — and the marker no output may carry.
const MARKER: &str = "MARKER-SECRET-123";

fn ctx(json: bool) -> Ctx {
    Ctx {
        json,
        ssh_config: None,
        settings_path: None,
        bookmarks_path: None,
        vault_path: None,
        // The **global options** the profile work added — the profile in
        // force, the notes, the timeout and the colour — are the
        // `Ctx::default()` ones, which is what a person who named none of them
        // gets. Spelling every field out here would break this fixture on
        // every flag the CLI grows; the same shape the other tests of this
        // crate use.
        ..Default::default()
    }
}

fn action(
    path: Option<PathBuf>,
    key_type: Option<&str>,
    comment: Option<&str>,
    no_passphrase: bool,
    stdin: bool,
) -> KeyAction {
    KeyAction::Generate {
        path,
        key_type: key_type.map(str::to_string),
        comment: comment.map(str::to_string),
        no_passphrase,
        stdin,
    }
}

/// Runs the command with the given bytes on its standard input.
///
/// `is_terminal` is the answer to "is this place a terminal" — the question
/// the three refusals are asked of.
fn run(action: KeyAction, input: &str, is_terminal: bool) -> Output {
    cmd_key::output_with_reading(
        &ctx(false),
        &action,
        Box::new(Cursor::new(input.as_bytes().to_vec())),
        is_terminal,
    )
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "emuterra-key-generate-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory");
    dir
}

#[test]
fn key_generate_writes_the_pair_and_prints_the_fingerprint() {
    let dir = temp_dir("pair");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path.clone()), None, Some("root@web-1"), false, true),
        &format!("{MARKER}\n"),
        false,
    );
    assert_eq!(out.code, EXIT_OK, "the key was written: {}", out.stderr);
    assert!(
        out.stdout.contains("SHA256:"),
        "the fingerprint is printed: {}",
        out.stdout
    );
    assert!(
        path.exists(),
        "the private key is there: {}",
        path.display()
    );
    let public = dir.join("id_ed25519.pub");
    assert!(public.exists(), "the public key is beside it");
    let line = std::fs::read_to_string(&public).expect("the public key");
    assert!(
        line.starts_with("ssh-ed25519 ") && line.trim_end().ends_with("root@web-1"),
        "the public key carries the comment: {line}"
    );
    // The private key is **encrypted** — the passphrase was given.
    let text = std::fs::read_to_string(&path).expect("the private key");
    let parsed =
        emuterra_sshcore::PrivateKey::from_openssh(text.trim()).expect("the key on disk parses");
    assert!(parsed.is_encrypted(), "the key on disk is encrypted");
    assert!(
        parsed.decrypt(MARKER).is_ok(),
        "the passphrase opens the key that was written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn key_generate_refuses_a_passphrase_on_a_pipe_without_stdin() {
    let dir = temp_dir("pipe");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path.clone()), None, None, false, false),
        &format!("{MARKER}\n"),
        false,
    );
    assert_eq!(
        out.code, EXIT_USAGE,
        "a passphrase on a pipe is refused: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("--stdin"),
        "the refusal names the flag that works: {}",
        out.stderr
    );
    assert!(
        !path.exists(),
        "nothing was written: the refusal is before the first write"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_passphrase_reaches_no_output() {
    let dir = temp_dir("marker");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path), None, None, false, true),
        &format!("{MARKER}\n"),
        false,
    );
    assert_eq!(out.code, EXIT_OK, "the key was written: {}", out.stderr);
    assert!(
        !out.stdout.contains(MARKER),
        "the passphrase is not in stdout: {}",
        out.stdout
    );
    assert!(
        !out.stderr.contains(MARKER),
        "the passphrase is not in stderr: {}",
        out.stderr
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_empty_passphrase_is_refused() {
    let dir = temp_dir("empty");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path.clone()), None, None, false, true),
        "\n",
        false,
    );
    assert_eq!(
        out.code, EXIT_USAGE,
        "an empty passphrase is refused: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("--no-passphrase"),
        "the refusal names the flag that says it out loud: {}",
        out.stderr
    );
    assert!(!path.exists(), "nothing was written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_different_passphrases_are_refused() {
    let dir = temp_dir("mismatch");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path.clone()), None, None, false, true),
        "one passphrase\nanother passphrase\n",
        true,
    );
    assert_eq!(
        out.code, EXIT_USAGE,
        "two different passphrases are refused: {}",
        out.stderr
    );
    assert!(
        !out.stderr.contains("one passphrase") && !out.stderr.contains("another passphrase"),
        "the refusal does not quote them: {}",
        out.stderr
    );
    assert!(!path.exists(), "nothing was written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_passphrase_writes_a_key_that_opens_without_one() {
    let dir = temp_dir("plain");
    let path = dir.join("id_ed25519");
    let out = run(
        action(Some(path.clone()), None, None, true, false),
        "",
        false,
    );
    assert_eq!(out.code, EXIT_OK, "the key was written: {}", out.stderr);
    let text = std::fs::read_to_string(&path).expect("the private key");
    let parsed =
        emuterra_sshcore::PrivateKey::from_openssh(text.trim()).expect("the key on disk parses");
    assert!(!parsed.is_encrypted(), "the key on disk is not encrypted");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_existing_file_is_never_overwritten() {
    let dir = temp_dir("exists");
    let path = dir.join("id_ed25519");
    std::fs::write(&path, b"the old key").expect("the file is there");
    let out = run(
        action(Some(path.clone()), None, None, true, false),
        "",
        false,
    );
    assert_eq!(
        out.code, EXIT_CONFIG,
        "a file that is there is a fault: {}",
        out.stderr
    );
    assert_eq!(
        std::fs::read(&path).expect("the file is untouched"),
        b"the old key",
        "the file's bytes are unchanged"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kind_of_key_the_build_does_not_have_is_refused() {
    let dir = temp_dir("dsa");
    let path = dir.join("id_dsa");
    let out = run(
        action(Some(path.clone()), Some("dsa"), None, true, false),
        "",
        false,
    );
    assert_eq!(
        out.code, EXIT_USAGE,
        "a kind of key the build does not have is refused: {}",
        out.stderr
    );
    assert!(
        out.stderr.contains("ed25519"),
        "the refusal names the kinds there are: {}",
        out.stderr
    );
    assert!(!path.exists(), "nothing was written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_json_output_carries_the_fingerprint_and_the_two_paths() {
    let dir = temp_dir("json");
    let path = dir.join("id_ed25519");
    let out = cmd_key::output_with_reading(
        &ctx(true),
        &action(Some(path.clone()), None, None, true, false),
        Box::new(Cursor::new(Vec::new())),
        false,
    );
    assert_eq!(out.code, EXIT_OK, "the key was written: {}", out.stderr);
    let doc: serde_json::Value =
        serde_json::from_str(&out.stdout).expect("the output is a JSON document");
    assert!(
        doc["fingerprint"]
            .as_str()
            .unwrap_or_default()
            .starts_with("SHA256:"),
        "the fingerprint is in the document: {}",
        out.stdout
    );
    assert!(
        doc["private_key"]
            .as_str()
            .unwrap_or_default()
            .ends_with("id_ed25519"),
        "the private key's path is in the document: {}",
        out.stdout
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_is_in_the_help() {
    // The command exists in the **program**, not only in the library: the
    // help is what a person reads.
    let out = crate::test_profile::cli()
        .args(["key", "generate", "--help"])
        .output()
        .expect("the program runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "the help exits 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    for flag in ["--stdin", "--no-passphrase", "--type", "--comment"] {
        assert!(text.contains(flag), "the help carries {flag}: {text}");
    }
}

// ---------------------------------------------------------------------------
// The passphrase is **asked for**, not waited for
// ---------------------------------------------------------------------------
//
// The seam above cannot say anything about the **question**: the reader
// writes it to the terminal, and the seam's "terminal" is a `Cursor` — a pipe
// with no echo and no screen. So this test arranges the terminal: a **pty** on
// Unix and the **ConPTY** pseudoconsole on Windows, the same way the secret
// reader's own test does (`tests/secret.rs`), and it reads the terminal's own
// transcript. What is in that transcript is what a person watching the screen
// saw.
//
// The claim of the row: the passphrase is read with the **echo off** and **a
// question on the screen** — `Passphrase: ` and `Passphrase again: ` — the way
// `secret set`, the vault's master password, `ai key set` and the export and
// import passphrases say theirs. A read with the echo off and nothing on the
// screen is a prompt-less cursor that stops answering until Enter, and a
// person cannot tell it from a hung program.

/// The passphrase of this test — made up here, typed twice, and never echoed.
const PASSPHRASE: &str = "MARKER-PASSPHRASE-616";

/// The script the terminal child runs: one `emt key generate`, and a
/// marker after it so the walk knows the command ended.
///
/// The paths are written into the file instead of passed as arguments because
/// the two shells quote differently, and nothing in it is a secret: the values
/// are only ever what the parent types at the terminal.
fn driver_script(dir: &Path, bin: &Path, key: &Path) -> PathBuf {
    let (name, body) = driver_script_text(bin, key);
    let path = dir.join(name);
    std::fs::write(&path, body).expect("the driver is written");
    path
}

#[cfg(unix)]
fn driver_script_text(bin: &Path, key: &Path) -> (&'static str, String) {
    let body = format!(
        "echo CTRL-BEFORE\n'{}' key generate '{}'\necho \"DONE-$?\"\n",
        bin.display(),
        key.display(),
    );
    ("drive.sh", body)
}

#[cfg(windows)]
fn driver_script_text(bin: &Path, key: &Path) -> (&'static str, String) {
    // `@echo off`, so that the transcript holds what the terminal echoed and not
    // the shell repeating its own commands back.
    let body = format!(
        "@echo off\r\necho CTRL-BEFORE\r\n\"{}\" key generate \"{}\"\r\necho DONE-%ERRORLEVEL%\r\n",
        bin.display(),
        key.display(),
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

#[test]
fn the_passphrase_is_asked_for_with_a_question_on_the_screen() {
    // The directory is the **temporary** one of the test framework, not the
    // helper above: that helper's name carries the thread's id in the debug
    // form, and `ThreadId(…)`'s parentheses are a `cmd.exe` metacharacter —
    // the command line would be split before the program ever ran.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let key = dir.path().join("id_ed25519");
    let script = driver_script(dir.path(), Path::new(env!("CARGO_BIN_EXE_emt")), &key);
    let mut pair =
        emuterra_ptyx::spawn(&pty_command(&script)).expect("the shell starts under a pty");
    let mut seen = String::new();

    // The **first** question: the passphrase, said before it is typed.
    until_seen(&mut seen, &mut *pair.master, "Passphrase: ", PATIENCE);
    type_at(&mut *pair.master, PASSPHRASE);
    // The **second** question: the confirmation, and it says that it is the
    // second one.
    until_seen(&mut seen, &mut *pair.master, "Passphrase again: ", PATIENCE);
    type_at(&mut *pair.master, PASSPHRASE);

    // The command ended, and it ended **well**: a non-zero code would mean the
    // passphrase was never read, and the transcript would be silent about a
    // secret that nobody typed in.
    until_seen(&mut seen, &mut *pair.master, "DONE-", PATIENCE);
    assert!(
        seen.contains("DONE-0"),
        "`key generate` wrote the key whose passphrase was typed in the dark:\n{seen}"
    );

    // The end of the transcript, in case an echo arrives after the last needle.
    drain_into(&mut seen, &mut *pair.master, Duration::from_millis(500));
    wait_for(&mut pair.child, PATIENCE);
    drop(pair);

    // **The claim of the row**: the passphrase was asked for, and it never
    // crossed the screen.
    assert!(
        seen.contains("Passphrase: ") && seen.contains("Passphrase again: "),
        "the passphrase is asked for with a question:\n{seen}"
    );
    assert!(
        !seen.contains(PASSPHRASE),
        "a passphrase typed at a terminal must not be echoed back into its own \
         scrollback:\n{seen}"
    );
    assert!(
        key.exists(),
        "the key the passphrase was asked for was written"
    );
}
