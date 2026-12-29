//! `emt export` — the export, as a script sees it.
//!
//! The claims are about **bytes and exit codes**: the file the command
//! writes, the text it prints and the code it leaves behind. The **five
//! password rules** are proved here, one test each:
//!
//! 1. without passwords is the default;
//! 2. A plain-text export with passwords needs `--plaintext` as well.
//! 3. the file is written **0600**;
//! 4. the passwords never reach the output;
//! 5. a host without a stored password is exported without one, and the
//!    summary counts it.
//!
//! The store is a **memory store** — the real one is a side effect on the
//! person's machine, and a test that wrote a secret into it would be a test
//! that changes the world.

// The `export` command is behind the `trust` feature: the credential store is the
// OS keyring, and on Linux that is 96 packages the fast CLI does not want.
//
// The gate is the same one the four other trust-backed CLI test files carry
// (`known_hosts.rs`, `password.rs`, `show.rs`, `vault.rs`), and it was missing
// **here** — so the file did not compile without the feature, and
// `cargo clippy --workspace --all-targets` without `--features
// emuterra-cli/trust` failed with:
//
//     error[E0425]: cannot find function `output_with_store_reading` in module
//                   `emuterra_cli::cmd_export`
//
// which is how the **Windows** lint gate
// (`cargo xwin clippy --workspace --all-targets --target x86_64-pc-windows-msvc`,
// the command the documentation gives) could not be run at all. Every gate that
// **runs** the tests enables the feature — `ci/test.sh`, `ci/win-test.sh` and
// the Linux clippy — so no test is lost by the gate; what is fixed is that a
// build without the feature compiles instead of failing.
#![cfg(feature = "trust")]

use std::path::{Path, PathBuf};

use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

/// The password every test uses.
const MARKER: &str = "MARKER-SECRET-123";

/// The scratch directory, the ssh config, the bookmarks file and the settings
/// file — the four files the command needs.
fn a_scratch() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let d = tempfile::tempdir().expect("a directory");
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).expect("the directory");
    let config = ssh.join("config");
    std::fs::write(&config, "Host web\n  HostName 192.0.2.10\n  User root\n").expect("config");
    let bookmarks = ssh.join("bookmarks.toml");
    let settings = ssh.join("settings.toml");
    (d, config, bookmarks, settings)
}

/// A bookmarks file with two hosts, one of them in a nested folder.
///
/// It is written through the **store's own API**, not as hand-written TOML:
/// the file's shape is the store's business, and a test that wrote it by
/// hand would break the day a field is added.
fn write_bookmarks(bookmarks: &Path, settings: &Path) {
    use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
    let store = BookmarkStore::with_settings(bookmarks.to_path_buf(), settings.to_path_buf());
    for (name, hostname, port, user) in [
        ("web-1", "192.0.2.10", 22u16, "root"),
        ("db-1", "192.0.2.11", 2222, "admin"),
    ] {
        store
            .upsert(Bookmark {
                name: name.to_string(),
                hostname: hostname.to_string(),
                user: user.to_string(),
                port,
                group: Some("PROD/db".to_string()),
                ..Default::default()
            })
            .expect("a bookmark");
    }
}

/// The store the export reads — a **memory** store, never the keyring.
fn a_store() -> MemoryStore {
    let store = MemoryStore::new();
    store
        .set(
            &SecretKey::ssh("192.0.2.10", 22, "root"),
            &Secret::new(MARKER),
        )
        .expect("the password is stored");
    store
}

/// The command's output, computed and not printed — the shape a test reads.
fn export(
    config: &Path,
    bookmarks: &Path,
    settings: &Path,
    args: &[&str],
    store: &MemoryStore,
) -> emuterra_cli::Output {
    let ctx = emuterra_cli::Ctx {
        json: false,
        ssh_config: Some(config.to_path_buf()),
        settings_path: Some(settings.to_path_buf()),
        bookmarks_path: Some(bookmarks.to_path_buf()),
        vault_path: None,
        ..Default::default()
    };
    let path = PathBuf::from(args[0]);
    let rest = &args[1..];
    let mut format = "json";
    let mut folder = None;
    let mut hosts: Vec<String> = Vec::new();
    let mut with_passwords = false;
    let mut plaintext = false;
    let mut force = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--format" => {
                format = rest[i + 1];
                i += 2;
            }
            "--folder" => {
                folder = Some(rest[i + 1].to_string());
                i += 2;
            }
            "--host" => {
                hosts.push(rest[i + 1].to_string());
                i += 2;
            }
            "--with-passwords" => {
                with_passwords = true;
                i += 1;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            "--plaintext" => {
                plaintext = true;
                i += 1;
            }
            other => panic!("an unknown argument: {other}"),
        }
    }
    let owned_hosts = hosts.clone();
    let args = emuterra_cli::cmd_export::ExportArgs {
        format,
        path: &path,
        folder: folder.as_deref(),
        hosts: &owned_hosts,
        with_passwords,
        plaintext,
        passphrase_stdin: false,
        mremoteng_password_stdin: false,
        force,
    };
    emuterra_cli::cmd_export::output_with_store_reading(
        &ctx,
        &args,
        store,
        &mut std::io::empty(),
        false,
    )
}

// ── rule 1: without passwords is the default ────────────────────────────────

#[test]
fn an_export_without_passwords_has_no_password_in_the_file() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[out.to_str().unwrap(), "--format", "json"],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    let text = std::fs::read_to_string(&out).expect("the file");
    assert!(!text.contains(MARKER), "the password is not in the file");
    assert!(
        result.stdout.contains("without passwords"),
        "{}",
        result.stdout
    );
}

// ── an existing file is not replaced ────────────────────────────────────────

#[test]
fn an_existing_file_is_replaced_only_with_force() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    std::fs::write(&out, "last month").expect("the old file");
    let run = |extra: &[&str]| {
        let mut args = vec![out.to_str().unwrap(), "--format", "json"];
        args.extend_from_slice(extra);
        export(&config, &bookmarks, &settings, &args, &a_store())
    };
    let refused = run(&[]);
    assert_eq!(refused.code, 2, "a usage fault");
    assert!(refused.stderr.contains("--force"), "{}", refused.stderr);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "last month");
    let forced = run(&["--force"]);
    assert_eq!(forced.code, 0, "{}", forced.stderr);
    assert_ne!(std::fs::read_to_string(&out).unwrap(), "last month");
}

// ── rule 2: the second confirmation ─────────────────────────────────────────

#[test]
fn a_plain_text_export_with_passwords_needs_the_second_confirmation() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "json",
            "--with-passwords",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 2, "a usage fault");
    assert!(result.stderr.contains("--plaintext"), "{}", result.stderr);
    assert!(
        !out.exists(),
        "**nothing is written** without the confirmation — the file must not exist"
    );
}

#[test]
fn with_the_confirmation_the_password_is_in_the_file() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "json",
            "--with-passwords",
            "--plaintext",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    let text = std::fs::read_to_string(&out).expect("the file");
    assert!(text.contains(MARKER), "the password is in the file");
}

#[test]
fn a_format_without_a_password_field_refuses_the_request() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.mxtsessions");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "mxtsessions",
            "--with-passwords",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 2, "a usage fault");
    assert!(
        result.stderr.contains("no password field"),
        "{}",
        result.stderr
    );
    assert!(!out.exists(), "nothing is written");
}

// ── rule 3: the file is 0600 ────────────────────────────────────────────────

#[test]
#[cfg(unix)]
fn the_exported_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[out.to_str().unwrap(), "--format", "json"],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    let mode = std::fs::metadata(&out)
        .expect("the file")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "the file is owner-only: {mode:o}");
}

// ── rule 4: the passwords never reach the output ───────────────────────────

#[test]
fn the_output_never_carries_a_password() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "json",
            "--with-passwords",
            "--plaintext",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(!result.stdout.contains(MARKER), "{}", result.stdout);
    assert!(!result.stderr.contains(MARKER), "{}", result.stderr);
}

// ── rule 5: the summary counts ──────────────────────────────────────────────

#[test]
fn the_summary_counts_the_passwords_and_the_ones_that_are_missing() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "json",
            "--with-passwords",
            "--plaintext",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(
        result
            .stdout
            .contains("2 hosts, 1 with a password, 1 without"),
        "{}",
        result.stdout
    );
}

// ── the formats and the tree ────────────────────────────────────────────────

#[test]
fn every_format_writes_a_file() {
    for format in ["json", "csv", "xlsx", "mxtsessions", "mremoteng", "putty"] {
        let (d, config, bookmarks, settings) = a_scratch();
        write_bookmarks(&bookmarks, &settings);
        let out = d.path().join(format!("sessions.{format}"));
        let result = export(
            &config,
            &bookmarks,
            &settings,
            &[out.to_str().unwrap(), "--format", format],
            &a_store(),
        );
        assert_eq!(result.code, 0, "{format}: {}", result.stderr);
        assert!(out.exists(), "{format}: the file is there");
        let bytes = std::fs::read(&out).expect("the file");
        assert!(!bytes.is_empty(), "{format}: the file is not empty");
        assert!(
            !String::from_utf8_lossy(&bytes).contains(MARKER),
            "{format}: the password is not in the file"
        );
    }
}

#[test]
fn the_csv_carries_the_folder_as_the_full_path() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.csv");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[out.to_str().unwrap(), "--format", "csv"],
        &a_store(),
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    let text = std::fs::read_to_string(&out).expect("the file");
    assert!(text.contains("PROD/db"), "{text}");
}

#[test]
fn a_folder_scope_narrows_the_export() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.json");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[
            out.to_str().unwrap(),
            "--format",
            "json",
            "--folder",
            "PROD/other",
        ],
        &a_store(),
    );
    assert_eq!(result.code, 8, "a folder that is not there");
    assert!(result.stderr.contains("PROD/other"), "{}", result.stderr);
}

#[test]
fn a_format_that_is_not_one_is_a_usage_fault() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.txt");
    let result = export(
        &config,
        &bookmarks,
        &settings,
        &[out.to_str().unwrap(), "--format", "nope"],
        &a_store(),
    );
    assert_eq!(result.code, 2, "a usage fault");
    assert!(
        result.stderr.contains("not an export format"),
        "{}",
        result.stderr
    );
}

// ── the native format ───────────────────────────────────────────────────────

#[test]
fn the_native_export_is_encrypted_and_the_password_is_not_in_the_file() {
    let (d, config, bookmarks, settings) = a_scratch();
    write_bookmarks(&bookmarks, &settings);
    let out = d.path().join("sessions.emtexport");
    let mut input = std::io::Cursor::new(b"export passphrase\n".to_vec());
    let ctx = emuterra_cli::Ctx {
        json: false,
        ssh_config: Some(config.clone()),
        settings_path: Some(settings.clone()),
        bookmarks_path: Some(bookmarks.clone()),
        vault_path: None,
        ..Default::default()
    };
    let args = emuterra_cli::cmd_export::ExportArgs {
        format: "emuterra",
        path: &out,
        folder: None,
        hosts: &[],
        with_passwords: true,
        plaintext: false,
        passphrase_stdin: true,
        mremoteng_password_stdin: false,
        force: false,
    };
    let result = emuterra_cli::cmd_export::output_with_store_reading(
        &ctx,
        &args,
        &a_store(),
        &mut input,
        false,
    );
    assert_eq!(result.code, 0, "{}", result.stderr);
    let bytes = std::fs::read(&out).expect("the file");
    assert!(!String::from_utf8_lossy(&bytes).contains(MARKER));
    assert_eq!(&bytes[..4], b"SEXP", "the file is an Emuterra export");
}
