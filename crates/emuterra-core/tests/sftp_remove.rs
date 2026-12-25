//! The recursive remove of a remote folder over the in-process SFTP server:
//! no network, no host. The path is relative (`./`), the way a pane that
//! starts in the server's home spells it.

use std::path::PathBuf;

use emuterra_core::sftp::{remove_tree, RemoveStep, SftpDirectoryLister};
use emuterra_session::Settings;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::{ClientConfig, RemotePath, SftpClient};

struct Fixture {
    lister: SftpDirectoryLister<tokio::io::DuplexStream>,
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture(name: &str, faults: Faults, links: &[(&str, &str)]) -> Fixture {
    let root = std::env::temp_dir().join(format!(
        "emuterra-core-sftp-remove-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("the served directory");
    tree(&root);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let server = TestServer::new(&root, faults);
    let (client_side, server_side) = tokio::io::duplex(1 << 20);
    let client = runtime.block_on(async {
        tokio::spawn(server.serve(server_side));
        let client = SftpClient::start(
            client_side,
            ClientConfig::from_settings(&Settings::default()),
        )
        .await
        .expect("the handshake works")
        .0;
        for (target, link) in links {
            client
                .symlink(&RemotePath::from_text(target), &RemotePath::from_text(link))
                .await
                .expect("the link");
        }
        client
    });
    Fixture {
        lister: SftpDirectoryLister::new(client, runtime),
        root,
    }
}

fn tree(root: &std::path::Path) {
    let play = root.join("docker/play");
    std::fs::create_dir_all(play.join(".cachedata/deep/.hidden")).unwrap();
    std::fs::write(play.join(".cachedata/index.db"), b"db").unwrap();
    std::fs::write(play.join(".cachedata/index.db-wal"), b"wal").unwrap();
    std::fs::write(play.join(".cachedata/deep/.hidden/x"), b"x").unwrap();
    std::fs::write(play.join("a.json"), b"{}").unwrap();
    std::fs::create_dir_all(root.join("outside")).unwrap();
    std::fs::write(root.join("outside/keep.txt"), b"keep").unwrap();
}

#[test]
fn a_folder_with_hidden_dirs_and_a_link_goes_by_its_relative_path() {
    let mut f = fixture(
        "all",
        Faults::default(),
        &[("/outside", "./docker/play/to-outside")],
    );
    // The link (made by the fixture) points at a folder that must survive.
    let report = remove_tree(&mut f.lister, "./docker/play", true);
    assert!(report.is_complete(), "{:?}", report.failures);
    assert!(!f.root.join("docker/play").exists());
    assert!(f.root.join("docker").exists());
    assert!(
        f.root.join("outside/keep.txt").exists(),
        "the link was not followed"
    );
}

#[test]
fn a_file_the_server_will_not_remove_is_named_and_the_rest_goes() {
    let mut f = fixture(
        "busy",
        Faults {
            refuse_remove_names: vec!["index.db-wal".to_string()],
            ..Faults::default()
        },
        &[],
    );
    let report = remove_tree(&mut f.lister, "./docker/play", true);
    assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
    let failure = &report.failures[0];
    assert_eq!(failure.path, "./docker/play/.cachedata/index.db-wal");
    assert_eq!(failure.step, RemoveStep::Remove);
    assert!(failure.sentence().contains("SSH_FX_FAILURE"));
    assert!(!failure.sentence().contains("listing"));
    assert!(f.root.join("docker/play/.cachedata/index.db-wal").exists());
    assert!(!f.root.join("docker/play/a.json").exists());
    assert!(!f.root.join("docker/play/.cachedata/deep").exists());
}
