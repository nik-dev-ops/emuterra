//! A **loopback SSH server that speaks SFTP** — for `ci/bench-transfer.sh`.
//!
//! ## What it is for
//!
//! The benchmark of a transfer needs a server to transfer **from** and **to**,
//! and the measurement of `emt get`'s memory needs a server that is a
//! **separate process**: the row is about the memory of the command, and a
//! command measured inside the process that serves the files would carry the
//! server's memory too.
//!
//! So this program is the fixture of `emuterra-sshcore` — a real `russh`
//! server — with the **SFTP subsystem** of `emuterra-sshfs` served over it.
//! It writes the files a client needs (a configuration, a `known_hosts` and a
//! private key), prints the port and the paths, and serves until it is
//! killed.
//!
//! ## The rules it obeys
//!
//! * **`127.0.0.1` only**, and the port is ephemeral unless `--port` says
//!   otherwise. The rule "no real host" is not a preference: the output of
//!   this program is copied into a measurement.
//! * **Example names only** — the user is `tester` unless `--user` says
//!   otherwise, and the alias is `fixture`.
//! * **The served tree is the one `--serve` names**, and it is the only thing
//!   the SFTP server can reach: a path that climbs out of it is refused by
//!   the server itself.
//!
//! ## Usage
//!
//! ```text
//! sftp-server --dir <DIR> [--serve <ROOT>] [--port N] [--user NAME]
//! ```
//!
//! The paths written into the configuration files are the ones `--dir` was
//! given, spelled with `/`: the program runs on the side that reads them.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
};
use emuterra_sshfs::test_server::{Faults, TestServer};
use tokio::net::TcpListener;

/// The address the server listens on. **The loopback and nothing else.**
const LOOPBACK: &str = "127.0.0.1";

/// The user the client authenticates as.
const DEFAULT_USER: &str = "tester";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = match value(&args, "--dir") {
        Some(d) => PathBuf::from(d),
        None => {
            eprintln!("sftp-server: --dir <DIR> is where the fixture files are written");
            return std::process::ExitCode::from(2);
        }
    };
    let serve_root = value(&args, "--serve")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("served"));
    let port = match value(&args, "--port") {
        Some(p) => match p.parse::<u16>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("sftp-server: --port wants a number, not `{p}`");
                return std::process::ExitCode::from(2);
            }
        },
        None => 0,
    };
    let user = value(&args, "--user").unwrap_or_else(|| DEFAULT_USER.to_string());
    let faults = match faults(&args) {
        Ok(faults) => faults,
        Err(reason) => {
            eprintln!("sftp-server: {reason}");
            return std::process::ExitCode::from(2);
        }
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("sftp-server: no async runtime: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve(dir, serve_root, port, user, faults)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sftp-server: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// The value of `flag`, or `None` when the flag is not on the command line.
fn value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).cloned()
}

/// The faults this fixture can be asked for, one `--fault NAME` each.
///
/// The names are the `Faults` table's own facts, and they exist for the tests:
/// a claim about bytes that did not arrive, a server that answers the status
/// code **9**, a server that stops answering and a server that writes the wrong
/// bytes needs a server that does those things.
fn faults(args: &[String]) -> Result<Faults, String> {
    let mut faults = Faults::default();
    let mut seen = 0usize;
    while let Some(at) = args.iter().skip(seen).position(|arg| arg == "--fault") {
        let index = seen + at;
        let Some(name) = args.get(index + 1) else {
            return Err("--fault needs a name".to_string());
        };
        match name.as_str() {
            "no-posix-rename" => faults.no_posix_rename = true,
            "no-rename" => faults.no_rename = true,
            "refuse-offset-write" => faults.refuse_offset_write = true,
            "corrupt-writes" => faults.corrupt_written_bytes = Some(32),
            "pad-writes" => faults.pad_written_bytes = Some(32),
            "enospc" => faults.enospc_after = Some(1024),
            "never-answer" => faults.never_answer = true,
            "never-answer-handshake" => faults.never_answer_handshake = true,
            "rename-refusal-mentions-existence" => faults.rename_refusal_mentions_existence = true,
            other => {
                return Err(format!(
                    "--fault `{other}` is not a fault this fixture knows; the names are \
                     no-posix-rename, no-rename, refuse-offset-write, corrupt-writes, \
                     pad-writes, enospc, never-answer, never-answer-handshake and \
                     rename-refusal-mentions-existence"
                ));
            }
        }
        seen = index + 2;
    }
    Ok(faults)
}

/// Raise the server, write the fixture files, and serve until the process ends.
async fn serve(
    dir: PathBuf,
    root: PathBuf,
    port: u16,
    user: String,
    faults: Faults,
) -> Result<(), String> {
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;

    // The **host** key: the one the client compares against `known_hosts`.
    let host_key = ed25519_key();
    // The **client** key: the one the client offers and the server accepts.
    let client_key = ed25519_key();

    let listener = TcpListener::bind((LOOPBACK, port))
        .await
        .map_err(|e| format!("cannot listen on {LOOPBACK}:{port}: {e}"))?;
    let bound = listener
        .local_addr()
        .map_err(|e| format!("the listener has no address: {e}"))?;

    // The handler that serves the **SFTP server** over the channel's stream.
    // The fixture knows nothing about SFTP: it hands the stream over and steps
    // back, which is what keeps `emuterra-sshcore` free of any dependency on
    // `emuterra-sshfs`.
    let served = root.clone();
    let injected = faults.clone();
    let handler: SubsystemHandler = Arc::new(move |request: SubsystemRequest| {
        let root = served.clone();
        let faults = injected.clone();
        tokio::spawn(async move {
            let server = TestServer::new(root, faults);
            server.serve(request.stream).await;
        });
    });

    let options = ServerOptions {
        host_key: host_key.clone(),
        authorized_keys: vec![client_key.public_key().clone()],
        subsystem: Some(handler),
        ..Default::default()
    };
    let handle = spawn(options, listener).await;

    // The files are written by the **library's** fixture writer, not here: the
    // test that proves the transfer and the program that is measured by it
    // must describe the same fixture, and two writers are two fixtures.
    let files = write_fixture(&dir, bound.port(), &user, &host_key, &client_key)?;

    // The lines a script reads: the port, the paths and the fact that the
    // files are ready. A script that waits for a file is a script that cannot
    // race the server's start-up.
    println!("port {}", bound.port());
    println!("dir {}", dir.display());
    println!("serve {}", root.display());
    println!("config {}", files.session_config.display());
    println!("ready");
    use std::io::Write;
    let _ = std::io::stdout().flush();

    // Serve until the process is killed. The handle is held so the server is
    // not shut down by the `Drop` that would otherwise run at the end of this
    // function.
    let _ = handle;
    std::future::pending::<()>().await;
    Ok(())
}
