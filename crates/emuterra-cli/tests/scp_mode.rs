//! `emt sftp --scp`, and `put`/`get`/`sftp` under `sftp.mode`. The fixture's server **refuses the SFTP subsystem** and serves the
//! streaming shell, so `auto` falls back to SCP, `sftp` fails with the refusal
//! and `--scp` never asks for SFTP.

#![cfg(all(feature = "trust", unix))]

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use emuterra_cli::cmd_sftp::{self, SftpArgs};
use emuterra_cli::cmd_transfer::{self, GetArgs, PutArgs};
use emuterra_cli::{Ctx, EXIT_OK};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_sshcore::test_support::{ed25519_key, spawn, write_fixture, ServerOptions};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const ALIAS: &str = "fixture";

struct Harness {
    #[allow(dead_code)]
    runtime: Runtime,
    #[allow(dead_code)]
    server: emuterra_sshcore::test_support::TestServerHandle,
    dir: PathBuf,
    config: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn harness(tag: &str) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!("emuterra-cli-scp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("served")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let listener = runtime.block_on(async { TcpListener::bind(("127.0.0.1", 0)).await.unwrap() });
    let port = listener.local_addr().unwrap().port();
    let host = ed25519_key();
    let client = ed25519_key();
    let files = write_fixture(&dir, port, "tester", &host, &client).expect("the fixture's files");
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            shell_home: Some(dir.join("home")),
            shell_streaming: true,
            ..Default::default()
        },
        listener,
    ));
    Harness {
        runtime,
        server,
        dir,
        config: files.session_config,
    }
}

fn ctx(harness: &Harness, mode: Option<&str>) -> Ctx {
    let settings = harness.dir.join("settings.toml");
    let mut text = format!(
        "transfer.journal_path = \"{}\"\n",
        harness
            .dir
            .join("transfers.json")
            .to_string_lossy()
            .replace('\\', "/")
    );
    if let Some(mode) = mode {
        text.push_str(&format!("sftp.mode = \"{mode}\"\n"));
    }
    std::fs::write(&settings, text).unwrap();
    Ctx {
        json: false,
        ssh_config: Some(harness.config.clone()),
        settings_path: Some(settings),
        bookmarks_path: Some(harness.dir.join("bookmarks.toml")),
        vault_path: Some(harness.dir.join("vault.dat")),
        ..Default::default()
    }
}

fn store() -> Arc<dyn SecretStore> {
    Arc::new(MemoryStore::new())
}

fn browser(ctx: &Ctx, scp: bool, words: &[&str]) -> emuterra_cli::Output {
    let args = SftpArgs {
        host: ALIAS.to_string(),
        command: words.iter().map(|w| w.to_string()).collect(),
        batch: None,
        stdin: false,
        scp,
        sudo: false,
    };
    cmd_sftp::output_with_store(ctx, &args, store(), &mut Cursor::new(Vec::new()))
}

fn sink() -> cmd_transfer::Progress {
    Arc::new(std::sync::Mutex::new(
        |_event: cmd_transfer::TransferProgress| {},
    ))
}

#[test]
fn the_scp_flag_lists_puts_and_gets() {
    let h = harness("flag");
    let served = h.dir.join("served");
    std::fs::write(served.join("seen.txt"), b"hello").unwrap();
    let ctx = ctx(&h, None);
    let served_text = served.to_string_lossy().into_owned();

    let out = browser(&ctx, true, &["ls", &served_text]);
    assert_eq!(out.code, EXIT_OK, "{:?}", out.stderr);
    assert!(out.stdout.contains("seen.txt"), "{:?}", out.stdout);

    let local = h.dir.join("up.bin");
    std::fs::write(&local, vec![9u8; 40_000]).unwrap();
    let out = browser(
        &ctx,
        true,
        &[
            "put",
            local.to_str().unwrap(),
            &format!("{served_text}/up.bin"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    assert_eq!(std::fs::read(served.join("up.bin")).unwrap().len(), 40_000);

    let back = h.dir.join("back.bin");
    let out = browser(
        &ctx,
        true,
        &[
            "get",
            &format!("{served_text}/up.bin"),
            back.to_str().unwrap(),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    assert_eq!(std::fs::read(&back).unwrap(), vec![9u8; 40_000]);
}

/// A `put` into a **folder that is there already** keeps the file's own name.
///
/// The **merge** rule over SCP: a destination that names a folder is
/// the destination, and the file lands under it under its own name. Without
/// the rule the SCP side took the folder's path for the file's own name, and
/// the bytes landed in a part file beside the folder.
#[test]
fn an_scp_put_into_an_existing_folder_keeps_the_files_own_name() {
    let h = harness("merge");
    let served = h.dir.join("served");
    std::fs::create_dir_all(served.join("into")).unwrap();
    let ctx = ctx(&h, None);
    let served_text = served.to_string_lossy().into_owned();

    let local = h.dir.join("merge-me.bin");
    std::fs::write(&local, vec![7u8; 40_000]).unwrap();
    let out = browser(
        &ctx,
        true,
        &[
            "put",
            local.to_str().unwrap(),
            &format!("{served_text}/into"),
        ],
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    let landed = served.join("into/merge-me.bin");
    assert!(
        landed.exists(),
        "the file kept its own name under the folder: {:?} {:?}",
        out.stdout,
        out.stderr
    );
    assert_eq!(std::fs::read(landed).unwrap().len(), 40_000);
    // No part file is left beside the folder.
    let names: Vec<String> = std::fs::read_dir(&served)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|name| name.contains("emuterra-part")),
        "no part file is left: {names:?}"
    );
}

#[test]
fn auto_falls_back_and_sftp_mode_does_not() {
    let h = harness("auto");
    let served = h.dir.join("served");
    std::fs::write(served.join("seen.txt"), b"hello").unwrap();
    let served_text = served.to_string_lossy().into_owned();

    // `auto` (the default): the subsystem is refused, SCP lists.
    let out = browser(&ctx(&h, None), false, &["ls", &served_text]);
    assert_eq!(out.code, EXIT_OK, "{:?}", out.stderr);
    assert!(out.stdout.contains("seen.txt"));

    // `sftp`: the refusal is the answer, nothing falls back.
    let out = browser(&ctx(&h, Some("sftp")), false, &["ls", &served_text]);
    assert_ne!(out.code, EXIT_OK, "{:?}", out.stdout);
    assert!(
        out.stderr.contains("refused the SFTP subsystem"),
        "{:?}",
        out.stderr
    );
}

#[test]
fn put_and_get_follow_the_mode() {
    let h = harness("putget");
    let served = h.dir.join("served");
    let served_text = served.to_string_lossy().into_owned();
    let local = h.dir.join("tree");
    std::fs::create_dir_all(local.join("sub")).unwrap();
    std::fs::write(local.join("a.txt"), b"alpha").unwrap();
    std::fs::write(local.join("sub/b.txt"), b"beta").unwrap();
    let ctx = ctx(&h, Some("scp"));

    let dest = format!("{ALIAS}:{served_text}/");
    let paths = [local.to_string_lossy().into_owned(), dest];
    let out = cmd_transfer::put_with(
        &ctx,
        &PutArgs {
            paths: &paths,
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        sink(),
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    assert_eq!(
        std::fs::read(served.join("tree/sub/b.txt")).unwrap(),
        b"beta"
    );

    let into = h.dir.join("into");
    std::fs::create_dir_all(&into).unwrap();
    let paths = [
        format!("{ALIAS}:{served_text}/tree"),
        into.to_string_lossy().into_owned(),
    ];
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &paths,
            verify: None,
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        sink(),
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    assert_eq!(std::fs::read(into.join("tree/a.txt")).unwrap(), b"alpha");

    // A verification level beyond the size is said, not skipped.
    let paths = [
        format!("{ALIAS}:{served_text}/tree/a.txt"),
        into.to_string_lossy().into_owned(),
    ];
    let out = cmd_transfer::get_with(
        &ctx,
        &GetArgs {
            paths: &paths,
            verify: Some("full"),
            parallel: None,
            stdin: false,
            sudo: false,
        },
        store(),
        sink(),
    );
    assert_eq!(out.code, EXIT_OK, "{:?} {:?}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("checks the size only"),
        "{:?}",
        out.stdout
    );
}

/// `get FILE DIR` and `get FILE DIR/` over SCP put the file into the existing
/// directory under the remote name.
#[test]
fn scp_get_into_an_existing_directory_uses_the_remote_name() {
    let h = harness("getdir");
    let served = h.dir.join("served");
    std::fs::write(served.join("seen.txt"), b"hello").unwrap();
    let remote = served.join("seen.txt").to_string_lossy().into_owned();
    let ctx = ctx(&h, None);
    for (tag, slash) in [("plain", ""), ("slash", "/")] {
        let dir = h.dir.join(format!("into-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        let out = browser(
            &ctx,
            true,
            &["get", &remote, &format!("{}{slash}", dir.display())],
        );
        assert_eq!(out.code, EXIT_OK, "{tag}: {} {}", out.stdout, out.stderr);
        assert_eq!(std::fs::read(dir.join("seen.txt")).unwrap(), b"hello");
    }
}

/// A one-command `get` over SCP that failed exits non-zero.
#[test]
fn scp_failed_get_exits_non_zero() {
    let h = harness("getfail");
    let served = h.dir.join("served");
    std::fs::write(served.join("seen.txt"), b"hello").unwrap();
    let remote = served.join("seen.txt").to_string_lossy().into_owned();
    let blocker = h.dir.join("a-file");
    std::fs::write(&blocker, b"x").unwrap();
    let out = browser(
        &ctx(&h, None),
        true,
        &["get", &remote, &format!("{}/inside", blocker.display())],
    );
    assert_ne!(out.code, EXIT_OK, "{} {}", out.stdout, out.stderr);
}
