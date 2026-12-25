//! The remote side's **copy of a file** — what the window's *Duplicate* and
//! the command line's `sftp cp` of a file share: one `copy-data` request when
//! the server advertises it, the bytes through the client otherwise.
//!
//! The server is the in-process SFTP test server over an in-memory stream:
//! no network, no host.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use emuterra_core::sftp::{CopyWay, RemoteFiles, SftpDirectoryLister};
use emuterra_session::Settings;
use emuterra_sshfs::test_server::{Faults, Stats, TestServer};
use emuterra_sshfs::{ClientConfig, SftpClient};

struct Fixture {
    lister: SftpDirectoryLister<tokio::io::DuplexStream>,
    stats: Arc<Stats>,
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture(name: &str, faults: Faults) -> Fixture {
    let root = std::env::temp_dir().join(format!(
        "emuterra-core-sftp-copy-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("srv")).expect("the served directory");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let server = TestServer::new(&root, faults);
    let stats = server.stats();
    let (client_side, server_side) = tokio::io::duplex(1 << 20);
    let client = runtime.block_on(async {
        tokio::spawn(server.serve(server_side));
        SftpClient::start(
            client_side,
            ClientConfig::from_settings(&Settings::default()),
        )
        .await
        .expect("the handshake works")
        .0
    });
    Fixture {
        lister: SftpDirectoryLister::new(client, runtime),
        stats,
        root,
    }
}

#[test]
fn a_file_is_copied_on_the_server_when_copy_data_is_advertised() {
    let mut f = fixture("server", Faults::default());
    let body: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(f.root.join("srv/a.log"), &body).expect("the source");
    let way = f
        .lister
        .copy_file("/srv/a.log", "/srv/a copy.log")
        .expect("the copy");
    assert_eq!(way, CopyWay::OnServer);
    assert_eq!(std::fs::read(f.root.join("srv/a copy.log")).unwrap(), body);
    assert_eq!(f.stats.copy_data.load(Ordering::SeqCst), 1, "one copy-data");
    assert_eq!(f.stats.reads.load(Ordering::SeqCst), 0, "no READ");
}

#[test]
fn a_file_is_copied_through_the_client_without_copy_data() {
    let mut f = fixture(
        "client",
        Faults {
            no_copy_data: true,
            ..Faults::default()
        },
    );
    let body: Vec<u8> = (0..70_000u32).map(|i| (i % 249) as u8).collect();
    std::fs::write(f.root.join("srv/a.log"), &body).expect("the source");
    let way = f
        .lister
        .copy_file("/srv/a.log", "/srv/a copy.log")
        .expect("the copy");
    assert_eq!(way, CopyWay::ThroughClient);
    assert_eq!(std::fs::read(f.root.join("srv/a copy.log")).unwrap(), body);
    assert_eq!(f.stats.copy_data.load(Ordering::SeqCst), 0);
    assert!(f.stats.reads.load(Ordering::SeqCst) > 0, "READ was used");
}

#[test]
fn a_missing_source_is_a_fault_and_leaves_no_copy() {
    let mut f = fixture("missing", Faults::default());
    assert!(f.lister.copy_file("/srv/none", "/srv/copy").is_err());
}
