//! The SFTP client and the in-process server, as tests.
//!
//! Every test runs over `tokio::io::duplex` — **no SSH, no host, no
//! network** — against the server of [`emuterra_sshfs::test_server`], which
//! serves a **temporary directory**.
//!
//! * **a reply reaches the request it answers** — the server answers a
//!   batch of sixteen **in the reverse order**, and every caller still gets
//!   its own answer; and
//! * **the pipeline depth is a ceiling** — the client never has more
//!   requests in flight than the depth says, and the server never sees
//!   more either.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_sshfs::client::{ClientConfig, ServerVersion, SftpClient, SftpError, TimeoutKind};
use emuterra_sshfs::test_server::{Faults, Stats, TestServer};
use emuterra_sshfs::{Attrs, CodecError, OpenFlags, RemotePath, StatusCode};
use tempfile::TempDir;
use tokio::io::DuplexStream;

/// The size of the in-memory channel the two ends talk over.
const CHANNEL: usize = 256 * 1024;

/// A client and a server that talk over an in-memory channel.
struct Pair {
    /// The client.
    client: SftpClient<DuplexStream>,
    /// What the server counted.
    stats: Arc<Stats>,
    /// The directory the server serves.
    root: TempDir,
    /// What the server said about itself.
    server: ServerVersion,
}

/// Starts a client and a server.
async fn pair(faults: Faults, settings: &Settings) -> Pair {
    let root = tempfile::tempdir().expect("a temporary directory");
    // The served root holds a **directory**: the server creates **no**
    // parents (OpenSSH's own `sftp-server` does not either), and a test
    // that leans on a server which does is a test that hides the defect the
    // product has to answer for.
    std::fs::create_dir_all(root.path().join("srv")).expect("the served directory");
    let server = TestServer::new(root.path(), faults);
    let stats = server.stats();
    let (client_side, server_side) = tokio::io::duplex(CHANNEL);
    tokio::spawn(server.serve(server_side));
    let (client, version) = SftpClient::start(client_side, ClientConfig::from_settings(settings))
        .await
        .expect("the handshake works");
    Pair {
        client,
        stats,
        root,
        server: version,
    }
}

/// The default settings, with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings.set(key, value).expect("the key is in the schema");
    settings
}

/// The default settings, with several keys changed.
fn settings_with_keys(pairs: &[(&str, &str)]) -> Settings {
    let mut settings = Settings::default();
    for (key, value) in pairs {
        settings.set(key, value).expect("the key is in the schema");
    }
    settings
}

/// The default settings.
fn settings() -> Settings {
    Settings::default()
}

/// Writes a file in the served directory.
fn write_file(root: &Path, name: &str, bytes: &[u8]) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().expect("the file has a parent")).expect("the directory");
    std::fs::write(path, bytes).expect("the file is written");
}

/// A remote path.
fn path(text: &str) -> RemotePath {
    RemotePath::from_text(text)
}

// ---------------------------------------------------------------------------
// The handshake
// ---------------------------------------------------------------------------

/// The handshake negotiates version three.
#[tokio::test]
async fn the_handshake_negotiates_version_three() {
    let pair = pair(Faults::default(), &settings()).await;
    assert_eq!(
        pair.server.version, 3,
        "the client speaks version three and the server answers it"
    );
    assert_eq!(
        pair.client.server().version,
        3,
        "the client keeps what the server said"
    );
}

/// The server's extensions reach the client.
#[tokio::test]
async fn the_handshake_reports_the_servers_extensions() {
    let pair = pair(Faults::default(), &settings()).await;
    assert!(
        pair.server.supports("posix-rename@openssh.com"),
        "the server's extensions reach the client: {:?}",
        pair.server.extensions
    );
}

/// The request size is the server's own limit when the server offers one.
///
/// The client's own `transfer.request_kb` is 256 KiB in this test and the
/// server says it takes 32 KiB — so the number that is in force is the
/// **server's**, and the client's is the ceiling above it.
#[tokio::test]
async fn the_request_size_is_the_servers_own_limit() {
    let settings = settings_with("transfer.request_kb", "256");
    let pair = pair(Faults::default(), &settings).await;
    assert_eq!(
        pair.client.config().request_bytes,
        32_768,
        "the server's `limits@openssh.com` lowers the client's own request size"
    );
}

// ---------------------------------------------------------------------------
// The twenty operations
// ---------------------------------------------------------------------------

/// `stat` reports the size of a file.
#[tokio::test]
async fn stat_reports_the_size_of_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let attrs = pair
        .client
        .stat(&path("/srv/web-1.log"))
        .await
        .expect("the file is there");
    assert_eq!(attrs.size, Some(5), "the file holds five bytes");
}

/// `lstat` reports the attributes of a path.
#[tokio::test]
async fn lstat_reports_the_attributes_of_a_path() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let attrs = pair
        .client
        .lstat(&path("/srv/web-1.log"))
        .await
        .expect("the file is there");
    assert_eq!(attrs.size, Some(5), "the file holds five bytes");
}

/// `fstat` reports the attributes of an open handle.
#[tokio::test]
async fn fstat_reports_the_attributes_of_an_open_handle() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    let attrs = pair
        .client
        .fstat(&handle)
        .await
        .expect("the handle is good");
    assert_eq!(attrs.size, Some(5), "the open file holds five bytes");
}

/// `setstat` changes the size of a file.
#[tokio::test]
async fn setstat_changes_the_size_of_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .setstat(&path("/srv/web-1.log"), &Attrs::with_size(0))
        .await
        .expect("the attributes are set");
    let length = std::fs::metadata(pair.root.path().join("srv/web-1.log"))
        .expect("the file is there")
        .len();
    assert_eq!(length, 0, "the file on the disk is empty now");
}

/// `fsetstat` changes the size of an open handle.
#[tokio::test]
async fn fsetstat_changes_the_size_of_an_open_handle() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    pair.client
        .fsetstat(&handle, &Attrs::with_size(2))
        .await
        .expect("the attributes are set");
    let length = std::fs::metadata(pair.root.path().join("srv/web-1.log"))
        .expect("the file is there")
        .len();
    assert_eq!(length, 2, "the file on the disk is two bytes long now");
}

/// `realpath` returns the canonical path.
#[tokio::test]
async fn realpath_returns_the_canonical_path() {
    let pair = pair(Faults::default(), &settings()).await;
    let canonical = pair
        .client
        .realpath(&path("/srv/./web-1.log"))
        .await
        .expect("the path is canonicalised");
    assert_eq!(
        canonical.as_str(),
        Some("/srv/web-1.log"),
        "the `.` is gone"
    );
}

/// `opendir` returns a handle.
#[tokio::test]
async fn opendir_returns_a_handle() {
    let pair = pair(Faults::default(), &settings()).await;
    std::fs::create_dir_all(pair.root.path().join("srv")).expect("the directory");
    let handle = pair
        .client
        .opendir(&path("/srv"))
        .await
        .expect("the directory opens");
    assert!(!handle.is_empty(), "the handle has a name");
}

/// `readdir` lists the entries of an open directory.
#[tokio::test]
async fn readdir_lists_the_entries_of_a_directory() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .opendir(&path("/srv"))
        .await
        .expect("the directory opens");
    let entries = pair
        .client
        .readdir(&handle)
        .await
        .expect("the directory is read")
        .expect("there is something to read");
    assert!(
        entries
            .iter()
            .any(|entry| entry.name.as_str() == Some("web-1.log")),
        "the file is in the listing: {:?}",
        entries
            .iter()
            .map(|entry| entry.name.to_string())
            .collect::<Vec<String>>()
    );
}

/// `close` releases the handle.
#[tokio::test]
async fn close_releases_the_handle() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    pair.client.close(&handle).await.expect("the handle closes");
    assert!(
        pair.client.close(&handle).await.is_err(),
        "a handle that is closed cannot be closed again"
    );
}

/// `open` returns a handle.
#[tokio::test]
async fn open_returns_a_handle() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    assert!(!handle.is_empty(), "the handle has a name");
}

/// A handle is **opaque bytes**, and the client keeps them that way.
///
/// The server issues handles that hold a `NUL` and bytes that are not
/// UTF-8 — and two handles that differ in exactly one invalid byte, which
/// a lossy decode would collapse into the same text. The client must send
/// the **same bytes** back on every request that names the handle, or the
/// server does not know which file the request is about.
///
/// This is the claim the critique named: a handle that was decoded with
/// `from_utf8_lossy` came back as `EF BF BD` and the server refused every
/// request that used it.
#[tokio::test]
async fn an_opaque_handle_is_the_same_bytes_on_the_way_back() {
    let pair = pair(
        Faults {
            opaque_handles: true,
            ..Default::default()
        },
        &settings(),
    )
    .await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    write_file(pair.root.path(), "srv/web-2.log", b"second");

    let first = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the first file opens");
    let second = pair
        .client
        .open(
            &path("/srv/web-2.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the second file opens");

    // The bytes are **not** text, and the two handles are **not** the same
    // bytes: this is what a lossy decode would throw away.
    assert!(
        first.as_bytes().contains(&0x00),
        "the handle holds a NUL: {:?}",
        first.as_bytes()
    );
    assert!(
        std::str::from_utf8(first.as_bytes()).is_err(),
        "the handle is not UTF-8: {:?}",
        first.as_bytes()
    );
    assert_ne!(
        first.as_bytes(),
        second.as_bytes(),
        "two handles are two handles"
    );

    // The requests that name the handle reach the file the server opened.
    let bytes = pair
        .client
        .read(&first, 0, 32)
        .await
        .expect("the first file is read");
    assert_eq!(bytes, b"hello".to_vec(), "the first file's bytes");
    let bytes = pair
        .client
        .read(&second, 0, 32)
        .await
        .expect("the second file is read");
    assert_eq!(bytes, b"second".to_vec(), "the second file's bytes");

    // And the attributes and the close name it too.
    let attrs = pair
        .client
        .fstat(&first)
        .await
        .expect("the first file is stat'ed");
    assert_eq!(attrs.size, Some(5), "the first file's size");
    pair.client
        .close(&first)
        .await
        .expect("the first handle closes");
    pair.client
        .close(&second)
        .await
        .expect("the second handle closes");
}

/// The same, for a **directory** handle: `opendir` and `readdir` name it.
#[tokio::test]
async fn an_opaque_directory_handle_reads_the_listing() {
    let pair = pair(
        Faults {
            opaque_handles: true,
            ..Default::default()
        },
        &settings(),
    )
    .await;
    std::fs::create_dir_all(pair.root.path().join("srv")).expect("the directory");
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .opendir(&path("/srv"))
        .await
        .expect("the directory opens");
    let entries = pair
        .client
        .readdir(&handle)
        .await
        .expect("the directory is read")
        .expect("there is something to read");
    assert!(
        entries
            .iter()
            .any(|entry| entry.name.as_str() == Some("web-1.log")),
        "the file is in the listing"
    );
    pair.client.close(&handle).await.expect("the handle closes");
}

/// `read` returns the bytes of a file.
#[tokio::test]
async fn read_returns_the_bytes_of_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    let bytes = pair
        .client
        .read(&handle, 0, 1024)
        .await
        .expect("the file is read");
    assert_eq!(bytes, b"hello".to_vec(), "the bytes are the file's bytes");
}

/// `write` puts the bytes into a file.
#[tokio::test]
async fn write_puts_the_bytes_into_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT | OpenFlags::TRUNC),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    pair.client
        .write(&handle, 0, b"hello")
        .await
        .expect("the write works");
    pair.client.close(&handle).await.expect("the handle closes");
    let bytes = std::fs::read(pair.root.path().join("srv/web-1.log")).expect("the file is there");
    assert_eq!(bytes, b"hello".to_vec(), "the file holds what was written");
}

/// `remove` deletes a file.
#[tokio::test]
async fn remove_deletes_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .remove(&path("/srv/web-1.log"))
        .await
        .expect("the file is removed");
    assert!(
        !pair.root.path().join("srv/web-1.log").exists(),
        "the file is gone"
    );
}

/// `mkdir` makes a directory.
#[tokio::test]
async fn mkdir_makes_a_directory() {
    let pair = pair(Faults::default(), &settings()).await;
    pair.client
        .mkdir(&path("/srv/db-1"), &Attrs::empty())
        .await
        .expect("the directory is made");
    assert!(
        pair.root.path().join("srv/db-1").is_dir(),
        "the directory is there"
    );
}

/// `rmdir` removes a directory.
#[tokio::test]
async fn rmdir_removes_a_directory() {
    let pair = pair(Faults::default(), &settings()).await;
    pair.client
        .mkdir(&path("/srv/db-1"), &Attrs::empty())
        .await
        .expect("the directory is made");
    pair.client
        .rmdir(&path("/srv/db-1"))
        .await
        .expect("the directory is removed");
    assert!(
        !pair.root.path().join("srv/db-1").exists(),
        "the directory is gone"
    );
}

/// `rename` moves a file.
#[tokio::test]
async fn rename_moves_a_file() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .rename(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect("the file is moved");
    assert!(
        pair.root.path().join("srv/web-2.log").exists()
            && !pair.root.path().join("srv/web-1.log").exists(),
        "the file is at its new name and not at its old one"
    );
}

/// `symlink` makes a link.
#[tokio::test]
async fn symlink_makes_a_link() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .symlink(&path("/srv/web-1.log"), &path("/srv/link"))
        .await
        .expect("the link is made");
    assert!(
        pair.client
            .readlink(&path("/srv/link"))
            .await
            .expect("the link is read")
            .as_str()
            == Some("/srv/web-1.log"),
        "the link points at the file"
    );
}

/// `readlink` reads the target of a link.
#[tokio::test]
async fn readlink_reads_the_target_of_a_link() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .symlink(&path("/srv/web-1.log"), &path("/srv/link"))
        .await
        .expect("the link is made");
    let target = pair
        .client
        .readlink(&path("/srv/link"))
        .await
        .expect("the link is read");
    assert_eq!(
        target.as_str(),
        Some("/srv/web-1.log"),
        "the target is the file's path"
    );
}

/// `posix-rename@openssh.com` renames over an existing file.
#[tokio::test]
async fn posix_rename_overwrites_the_target() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"one");
    write_file(pair.root.path(), "srv/web-2.log", b"two");
    pair.client
        .posix_rename(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect("the rename works");
    let bytes = std::fs::read(pair.root.path().join("srv/web-2.log")).expect("the file is there");
    assert_eq!(
        bytes,
        b"one".to_vec(),
        "the target holds what the source held"
    );
}

/// `statvfs@openssh.com` reports the capacity of the file system.
#[tokio::test]
async fn statvfs_reports_capacity() {
    let pair = pair(Faults::default(), &settings()).await;
    let capacity = pair
        .client
        .statvfs(&path("/srv"))
        .await
        .expect("the capacity is reported");
    assert_eq!(
        capacity.block_size, 4096,
        "the block size is the server's own"
    );
}

/// `fsync@openssh.com` flushes an open handle.
#[tokio::test]
async fn fsync_succeeds() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE),
            &Attrs::empty(),
        )
        .await
        .expect("the file opens");
    pair.client
        .fsync(&handle)
        .await
        .expect("the handle is flushed");
}

// ---------------------------------------------------------------------------
// The claims that a happy path cannot see
// ---------------------------------------------------------------------------

/// A reply reaches the request it answers — **even out of order**.
///
/// The server answers a batch of sixteen **in the reverse order**, and
/// every caller still gets the answer to its own request. A client that
/// matched the answers by their arrival order would give every caller
/// somebody else's path.
#[tokio::test]
async fn replies_out_of_order_reach_their_requests() {
    let settings = settings_with("transfer.pipeline_depth", "16");
    let faults = Faults {
        reverse_replies: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings).await;

    let mut handles = Vec::new();
    for index in 0..16 {
        let client = pair.client.clone();
        let remote = path(&format!("/srv/file-{index}.log"));
        handles.push(tokio::spawn(async move { client.realpath(&remote).await }));
    }
    let mut answers = Vec::new();
    for handle in handles {
        answers.push(handle.await.expect("the task is not a panic"));
    }

    for (index, answer) in answers.iter().enumerate() {
        let answer = answer.as_ref().expect("the path is canonicalised");
        assert_eq!(
            answer.as_str(),
            Some(format!("/srv/file-{index}.log").as_str()),
            "the answer reached the request that asked for it"
        );
    }
    assert!(
        pair.stats
            .reversed_batches
            .load(std::sync::atomic::Ordering::SeqCst)
            > 0,
        "the server really did answer a batch in the reverse order"
    );
    assert_eq!(
        pair.stats.max_outstanding(),
        16,
        "the in-flight counter saw all sixteen requests before replies arrived"
    );
}

/// No more than the pipeline depth is in flight.
///
/// The depth is a ceiling the client keeps: with a depth of two, the
/// server never sees a third request unanswered, however many the caller
/// asks for at once.
#[tokio::test]
async fn no_more_than_the_pipeline_depth_is_in_flight() {
    let settings = settings_with("transfer.pipeline_depth", "2");
    let faults = Faults {
        hold_replies: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings).await;

    let mut handles = Vec::new();
    for index in 0..8 {
        let client = pair.client.clone();
        let remote = path(&format!("/srv/file-{index}.log"));
        handles.push(tokio::spawn(async move { client.realpath(&remote).await }));
    }

    for handle in handles {
        let _ = handle.await;
    }
    assert_eq!(
        pair.stats.max_outstanding(),
        2,
        "the server never had more than the depth unanswered"
    );
    assert!(
        pair.client.in_flight() <= 2,
        "the client never had more than the depth in flight"
    );
}

/// The default L1 window uses the schema's full bounded request depth.
#[test]
fn the_default_pipeline_window_uses_thirty_two_requests() {
    let settings = Settings::default();
    assert_eq!(
        ClientConfig::from_settings(&settings).pipeline_depth,
        32,
        "the client receives the schema's bounded 32-request window"
    );
}

/// The listing leaves out `.`, `..` and the repeats.
#[tokio::test]
async fn listing_filters_dot_and_dotdot_and_duplicates() {
    let faults = Faults {
        duplicate_entries: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let entries = pair
        .client
        .listdir(&path("/srv"))
        .await
        .expect("the directory is listed");
    let names: Vec<String> = entries.iter().map(|entry| entry.name.to_string()).collect();
    assert_eq!(
        names,
        vec!["web-1.log".to_string()],
        "the listing holds the file and nothing else"
    );
}

/// An empty directory lists empty.
#[tokio::test]
async fn an_empty_directory_lists_empty() {
    let pair = pair(Faults::default(), &settings()).await;
    std::fs::create_dir_all(pair.root.path().join("srv")).expect("the directory");
    let entries = pair
        .client
        .listdir(&path("/srv"))
        .await
        .expect("the directory is listed");
    assert!(entries.is_empty(), "the listing is empty: {entries:?}");
}

/// A link is reported by `lstat` and followed by `stat`.
#[tokio::test]
async fn a_symlink_is_reported_by_lstat_and_followed_by_stat() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    pair.client
        .symlink(&path("/srv/web-1.log"), &path("/srv/link"))
        .await
        .expect("the link is made");

    let link = pair
        .client
        .lstat(&path("/srv/link"))
        .await
        .expect("the link is there");
    let followed = pair
        .client
        .stat(&path("/srv/link"))
        .await
        .expect("the link is followed");

    assert_ne!(
        link.size, followed.size,
        "the link itself and its target are two different things"
    );
    assert_eq!(followed.size, Some(5), "the target holds five bytes");
}

/// A closed stream fails every request that is waiting.
#[tokio::test]
async fn a_closed_stream_fails_every_pending_request() {
    let faults = Faults {
        drop_after: Some(0),
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;

    let mut handles = Vec::new();
    for index in 0..4 {
        let client = pair.client.clone();
        let remote = path(&format!("/srv/file-{index}.log"));
        handles.push(tokio::spawn(async move { client.realpath(&remote).await }));
    }
    for handle in handles {
        let answer = handle.await.expect("the task is not a panic");
        assert!(
            answer.is_err(),
            "a request whose answer can never come is failed, not waited for"
        );
    }
    assert!(
        pair.stats.dropped.load(std::sync::atomic::Ordering::SeqCst),
        "the server really did drop the stream"
    );
}

// ---------------------------------------------------------------------------
// The refusals
// ---------------------------------------------------------------------------

/// A rename the server refuses is an error, and the error is the server's
/// own sentence.
#[tokio::test]
async fn a_rename_the_server_refuses_is_an_error() {
    let faults = Faults {
        no_rename: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let error = pair
        .client
        .rename(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect_err("the server refuses the rename");
    match error {
        SftpError::Status { message, .. } => assert!(
            message.contains("rename"),
            "the server's own sentence: {message}"
        ),
        other => panic!("the error is the server's refusal: {other:?}"),
    }
}

/// A rename over an existing target answers the **code nine**.
///
/// The v3 `RENAME` refuses an existing target with the status code **9**
/// (`SSH_FX_FILE_ALREADY_EXISTS`), and OpenSSH's own `sftp-server` answers
/// it with the one word *"rename"* — a sentence that does not mention
/// existence at all.
///
/// The client hands the **code** over, decoded **as itself**, because the
/// backend's answer to *"is the target there?"* is the code and not the
/// server's sentence: a client that read the English fell through to a
/// direct write and left a **partial** file where the old one had been, and
/// a sentence such as *"the parent directory does not exist"* matched the
/// other way and **deleted** a good file.
///
/// The claim is made on the **decoded** code and on the message, so that a
/// codec that answered `Unknown(9)` — and a server whose sentence changed —
/// cannot pass it.
#[tokio::test]
async fn a_rename_over_an_existing_target_answers_the_code_nine() {
    let pair = pair(Faults::default(), &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"one");
    write_file(pair.root.path(), "srv/web-2.log", b"two");
    let error = pair
        .client
        .rename(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect_err("the rename over an existing target is refused");
    match error {
        SftpError::Status { code, message } => {
            assert_eq!(
                code,
                StatusCode::FileAlreadyExists,
                "the code is the protocol's own and it is decoded as itself: the sentence is not \
                 evidence"
            );
            assert_eq!(
                message, "rename",
                "the message is the one word OpenSSH's own server sends — and it does not say \
                 \"exist\", which is why the code is the evidence"
            );
            assert!(
                !message.to_ascii_lowercase().contains("exist"),
                "the message does not mention existence: a client that read the English could \
                 not have known what the refusal meant"
            );
        }
        other => panic!("the error is the server's refusal: {other:?}"),
    }
    assert_eq!(
        StatusCode::from_u32(9),
        StatusCode::FileAlreadyExists,
        "the number 9 is the code, and it is decoded as the code"
    );
    assert_eq!(
        StatusCode::FileAlreadyExists.to_u32(),
        9,
        "the code carries its number back"
    );
    assert!(
        pair.root.path().join("srv/web-2.log").exists(),
        "the target is still there: the refusal did not touch it"
    );
}

/// A write that is not at the end of the file is refused.
#[tokio::test]
async fn a_write_that_is_not_at_the_end_is_refused() {
    let faults = Faults {
        refuse_offset_write: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    let error = pair
        .client
        .write(&handle, 4096, b"hello")
        .await
        .expect_err("the server refuses the write");
    assert!(
        matches!(error, SftpError::Status { .. }),
        "the refusal is the server's: {error:?}"
    );
}

/// The server's **padding** makes the file that lands longer than the file
/// that was sent.
///
/// It is the fault the CLI's failed-verification test uses, and it is proved
/// here at the level it lives: the write **succeeds** — the server says so —
/// and the file on the disk is longer than the bytes that were written. A
/// verification that compares the two sizes sees the difference, and nothing
/// has to race the runner to see it.
#[tokio::test]
async fn a_padded_write_lands_a_longer_file() {
    let faults = Faults {
        pad_written_bytes: Some(4),
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    pair.client
        .write(&handle, 0, b"hello")
        .await
        .expect("the write succeeds — the server says so");
    pair.client
        .close(&handle)
        .await
        .expect("the file is closed");

    let attrs = pair
        .client
        .stat(&path("/srv/web-1.log"))
        .await
        .expect("the file is there");
    assert_eq!(
        attrs.size,
        Some(9),
        "the file holds the five bytes that were sent and the four the \
         server appended"
    );
    let on_disk = std::fs::read(pair.root.path().join("srv/web-1.log")).expect("the file");
    assert_eq!(on_disk.len(), 9, "the file on the disk is the longer one");
    assert_eq!(
        &on_disk[..5],
        b"hello",
        "the bytes that were sent are the bytes that were sent"
    );
}

/// A server that writes **other bytes** of the **same length** is caught by a
/// hash and not by a size.
///
/// The fault is `corrupt_written_bytes`: the server flips the first bytes of
/// the file, so the file that lands is **the same size** and holds **other
/// bytes**. It is what a level that compares the two sizes cannot see.
#[tokio::test]
async fn a_corrupted_write_lands_the_same_length_with_other_bytes() {
    let faults = Faults {
        corrupt_written_bytes: Some(3),
        ..Default::default()
    };
    let pair = pair(faults, &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    pair.client
        .write(&handle, 0, b"hello")
        .await
        .expect("the write succeeds — the server says so");
    pair.client
        .close(&handle)
        .await
        .expect("the file is closed");

    let attrs = pair
        .client
        .stat(&path("/srv/web-1.log"))
        .await
        .expect("the file is there");
    assert_eq!(
        attrs.size,
        Some(5),
        "the file is **the same size** — the corruption changed the bytes and \
         not the length"
    );
    let on_disk = std::fs::read(pair.root.path().join("srv/web-1.log")).expect("the file");
    assert_eq!(on_disk.len(), 5, "the file on the disk is the same size");
    assert_eq!(
        &on_disk[..3],
        &[b'h' ^ 0xFF, b'e' ^ 0xFF, b'l' ^ 0xFF],
        "the first three bytes are the **other** bytes the server wrote"
    );
    assert_eq!(
        &on_disk[3..],
        b"lo",
        "the rest of the file is the file that was sent"
    );
}

/// A server that does not offer `posix-rename@openssh.com` is told so.
#[tokio::test]
async fn a_posix_rename_a_server_does_not_offer_is_refused() {
    let faults = Faults {
        no_posix_rename: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    assert!(
        !pair.server.supports("posix-rename@openssh.com"),
        "the server does not offer it"
    );
    let error = pair
        .client
        .posix_rename(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect_err("the client does not use an extension the server refused");
    assert!(
        matches!(error, SftpError::NotAdvertised(_)),
        "the refusal names the extension: {error:?}"
    );
}

/// A write that does not fit on the disk is refused, and the server's own
/// sentence is kept.
#[tokio::test]
async fn a_write_past_the_full_disk_is_refused() {
    let faults = Faults {
        enospc_after: Some(0),
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    let error = pair
        .client
        .write(&handle, 0, b"hello")
        .await
        .expect_err("the disk is full");
    match error {
        SftpError::Status { message, .. } => assert!(
            message.contains("No space left on device"),
            "the server's own sentence: {message}"
        ),
        other => panic!("the error is the server's refusal: {other:?}"),
    }
}

/// A request that is larger than the client's own limit is refused before
/// it is sent.
#[tokio::test]
async fn a_request_larger_than_the_limit_is_refused() {
    let pair = pair(Faults::default(), &settings()).await;
    let handle = pair
        .client
        .open(
            &path("/srv/web-1.log"),
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT),
            &Attrs::empty(),
        )
        .await
        .expect("the file is created");
    let error = pair
        .client
        .write(
            &handle,
            0,
            &vec![0u8; pair.client.config().request_bytes + 1],
        )
        .await
        .expect_err("the write is too large");
    assert!(
        matches!(error, SftpError::TooLarge { .. }),
        "the refusal names the size: {error:?}"
    );
}

/// A file that is not there is refused, and the refusal is the server's.
#[tokio::test]
async fn a_file_that_is_not_there_is_refused() {
    let pair = pair(Faults::default(), &settings()).await;
    let error = pair
        .client
        .stat(&path("/srv/no-such-file.log"))
        .await
        .expect_err("the file is not there");
    assert!(
        matches!(error, SftpError::Status { .. }),
        "the refusal is the server's: {error:?}"
    );
}

/// A path that climbs out of the served directory is refused.
#[tokio::test]
async fn a_path_that_climbs_out_is_refused() {
    let pair = pair(Faults::default(), &settings()).await;
    let error = pair
        .client
        .stat(&path("/srv/../../etc/passwd"))
        .await
        .expect_err("the path may not climb out");
    assert!(
        matches!(error, SftpError::Status { .. }),
        "the refusal is the server's: {error:?}"
    );
}

/// A slow server does not block the caller for ever — the client waits
/// for its own answer and no longer.
#[tokio::test]
async fn a_slow_server_is_waited_for_and_the_call_still_answers() {
    let faults = Faults {
        delay_readdir: Some(Duration::from_millis(50)),
        ..Faults::default()
    };
    let pair = pair(faults, &settings()).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let handle = pair
        .client
        .opendir(&path("/srv"))
        .await
        .expect("the directory opens");
    let entries = pair
        .client
        .readdir(&handle)
        .await
        .expect("the slow listing arrives")
        .expect("there is something to read");
    assert!(
        entries
            .iter()
            .any(|entry| entry.name.as_str() == Some("web-1.log")),
        "the listing holds the file"
    );
}

// ---------------------------------------------------------------------------
// The windows and the row limit
// ---------------------------------------------------------------------------

/// The stall window the test gives the client.
///
/// It is a **named** number: a test that waits for ever is not a test, and
/// a test that waits for a number nobody wrote down is a test nobody can
/// repeat.
const STALL_WINDOW: Duration = Duration::from_millis(200);

/// The connect window the test gives the client.
const CONNECT_WINDOW: Duration = Duration::from_millis(200);

/// How long the test waits for the client to give up.
///
/// It is the bound that turns a hang into a failure.
const FAILURE_BOUND: Duration = Duration::from_secs(10);

/// The slack the measured time may have over the window.
///
/// A window is a **timer**, and a timer on a loaded machine fires late.
/// The slack is generous enough for a loaded machine and far below the
/// idle window (30 s), so a client that used the idle window instead of
/// the stall one still fails this test.
const MEASURED_SLACK: Duration = Duration::from_secs(5);

/// A server that stops answering fails inside the stall window.
///
/// The failure is a **named fault**, it arrives inside the stall window,
/// and the sentence the window shows is *"the server stopped answering"*
/// and not *"listing…"* for ever.
#[tokio::test]
async fn a_server_that_never_answers_fails_within_the_stall_window() {
    let settings = settings_with("transfer.timeout.stall_ms", "200");
    let faults = Faults {
        never_answer: true,
        ..Faults::default()
    };
    let pair = pair(faults, &settings).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");

    let started = tokio::time::Instant::now();
    let answered =
        tokio::time::timeout(FAILURE_BOUND, pair.client.stat(&path("/srv/web-1.log"))).await;
    let elapsed = started.elapsed();

    let error = match answered {
        Ok(Err(error)) => error,
        Ok(Ok(_)) => panic!("the client answered a server that never answers"),
        Err(_) => panic!("the client waited for ever; the bound is {FAILURE_BOUND:?}"),
    };
    match &error {
        SftpError::Timeout { kind, after } => {
            assert_eq!(
                *kind,
                TimeoutKind::Stall,
                "the stall window is the one that fired"
            );
            assert_eq!(*after, STALL_WINDOW, "the fault names the window it waited");
        }
        other => panic!("the fault is a timeout: {other:?}"),
    }
    assert!(
        elapsed < STALL_WINDOW + MEASURED_SLACK,
        "the failure came after {elapsed:?} and the stall window is {STALL_WINDOW:?}"
    );
    assert!(
        error.to_string().contains("the server stopped answering"),
        "the window says what happened: {error}"
    );
}

/// A server that never answers the handshake fails inside the connect
/// window.
///
/// A request with both response windows disabled still has an explicit
/// cancellation path for pane shutdown.
#[tokio::test]
async fn zero_timeout_request_can_be_cancelled() {
    let settings = settings_with_keys(&[
        ("transfer.timeout.idle_ms", "0"),
        ("transfer.timeout.stall_ms", "0"),
    ]);
    let pair = pair(
        Faults {
            never_answer: true,
            ..Faults::default()
        },
        &settings,
    )
    .await;
    let client = pair.client.clone();
    let request = tokio::spawn(async move { client.stat(&path("/srv/web-1.log")).await });
    tokio::time::sleep(Duration::from_millis(10)).await;
    pair.client.cancel_pending();

    let result = tokio::time::timeout(Duration::from_secs(1), request)
        .await
        .expect("cancel wakes an unbounded request")
        .expect("request task completed");
    assert!(matches!(result, Err(SftpError::Closed)));
}

/// The handshake is the client's own connect: a server that accepts the
/// connection and never says which version it speaks is a **named fault**
/// and not a caller that waits for ever.
#[tokio::test]
async fn a_server_that_never_answers_the_handshake_fails_within_the_connect_window() {
    let settings = settings_with("transfer.timeout.connect_ms", "200");
    let faults = Faults {
        never_answer_handshake: true,
        ..Faults::default()
    };
    let root = tempfile::tempdir().expect("a temporary directory");
    let server = TestServer::new(root.path(), faults);
    let (client_side, server_side) = tokio::io::duplex(CHANNEL);
    tokio::spawn(server.serve(server_side));

    let started = tokio::time::Instant::now();
    let opened = tokio::time::timeout(
        FAILURE_BOUND,
        SftpClient::start(client_side, ClientConfig::from_settings(&settings)),
    )
    .await;
    let elapsed = started.elapsed();

    let error = match opened {
        Ok(Err(error)) => error,
        Ok(Ok(_)) => panic!("the client opened a session with a server that never answers"),
        Err(_) => panic!("the client waited for ever; the bound is {FAILURE_BOUND:?}"),
    };
    match &error {
        SftpError::Timeout { kind, after } => {
            assert_eq!(
                *kind,
                TimeoutKind::Connect,
                "the connect window is the one that fired"
            );
            assert_eq!(
                *after, CONNECT_WINDOW,
                "the fault names the window it waited"
            );
        }
        other => panic!("the fault is a timeout: {other:?}"),
    }
    assert!(
        elapsed < CONNECT_WINDOW + MEASURED_SLACK,
        "the failure came after {elapsed:?} and the connect window is {CONNECT_WINDOW:?}"
    );
}

/// The windows and the row limit come from the schema.
///
/// The client's config holds **plain numbers**: the schema is read once,
/// at the door, and the request path never learns a key's name. A key
/// that is not there falls back to the schema's own default, so this
/// crate holds no second copy of a default that could drift.
#[tokio::test]
async fn the_windows_and_the_row_limit_are_read_from_the_schema() {
    let settings = settings_with_keys(&[
        ("transfer.timeout.connect_ms", "1111"),
        ("transfer.timeout.idle_ms", "2222"),
        ("transfer.timeout.stall_ms", "3333"),
        ("transfer.file_list_limit", "44"),
    ]);
    let config = ClientConfig::from_settings(&settings);
    assert_eq!(
        config.connect_timeout,
        Duration::from_millis(1111),
        "the connect window comes from the schema"
    );
    assert_eq!(
        config.idle_timeout,
        Duration::from_millis(2222),
        "the idle window comes from the schema"
    );
    assert_eq!(
        config.stall_timeout,
        Duration::from_millis(3333),
        "the stall window comes from the schema"
    );
    assert_eq!(config.list_limit, 44, "the row limit comes from the schema");
}

/// A listing is cut at the limit and says so.
///
/// The limit is `transfer.file_list_limit` — the same row limit the
/// directory cache holds — and the client stops reading there, because
/// holding the rest is the thing the limit exists to prevent.
#[tokio::test]
async fn a_listing_is_cut_at_the_limit_and_says_so() {
    let settings = settings_with("transfer.file_list_limit", "3");
    let pair = pair(Faults::default(), &settings).await;
    for index in 0..5 {
        write_file(pair.root.path(), &format!("srv/web-{index}.log"), b"hello");
    }
    let listing = pair
        .client
        .listdir_cut(&path("/srv"))
        .await
        .expect("the directory is listed");
    assert_eq!(
        listing.entries.len(),
        3,
        "the listing holds the limit's worth of entries"
    );
    assert!(listing.truncated, "the listing says it was cut");
}

/// A listing that fits is not cut.
#[tokio::test]
async fn a_listing_that_fits_is_not_cut() {
    let settings = settings_with("transfer.file_list_limit", "10");
    let pair = pair(Faults::default(), &settings).await;
    write_file(pair.root.path(), "srv/web-1.log", b"hello");
    let listing = pair
        .client
        .listdir_cut(&path("/srv"))
        .await
        .expect("the directory is listed");
    assert_eq!(listing.entries.len(), 1, "the listing holds the file");
    assert!(!listing.truncated, "the listing was not cut");
}

/// A zero setting still obeys the UI's hard ceiling.
#[tokio::test]
async fn a_zero_listing_limit_is_capped_and_says_so() {
    let settings = settings_with("transfer.file_list_limit", "0");
    let pair = pair(Faults::default(), &settings).await;
    // 100,001 small files. The directory is made once and the files are written
    // from several threads: the per-file `create_dir_all` and the one-at-a-time
    // creation were ~60 s of this test on a Windows volume, and the listing the
    // test is about takes a fraction of a second.
    let srv = pair.root.path().join("srv");
    std::fs::create_dir_all(&srv).expect("the directory");
    let workers = 16usize;
    std::thread::scope(|scope| {
        for lane in 0..workers {
            let srv = &srv;
            scope.spawn(move || {
                for index in (lane..=100_000).step_by(workers) {
                    std::fs::write(srv.join(format!("entry-{index:06}.log")), b"x")
                        .expect("the file is written");
                }
            });
        }
    });

    let listing = pair
        .client
        .listdir_cut(&path("/srv"))
        .await
        .expect("the directory listing is capped");
    assert_eq!(listing.entries.len(), 100_000);
    assert!(listing.truncated, "the cap is reported as a cut listing");

    // Removing the 100,001 files is as slow as writing them when the temporary
    // directory is dropped one entry at a time; remove them from the same number
    // of threads. (The directory itself still goes with the pair's root.)
    let names: Vec<std::path::PathBuf> = std::fs::read_dir(&srv)
        .expect("the directory is read")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    std::thread::scope(|scope| {
        for chunk in names.chunks(names.len().div_ceil(workers).max(1)) {
            scope.spawn(move || {
                for file in chunk {
                    let _ = std::fs::remove_file(file);
                }
            });
        }
    });
}

/// A listing that cannot carry a cut is refused with a named fault.
///
/// `listdir` cannot tell a whole listing from a part of one, and a caller
/// that acted on a part of one would act on a directory it has not really
/// seen. The refusal is **named**: a program can act on it, and a person
/// reading it learns which limit to raise.
#[tokio::test]
async fn the_listing_that_cannot_carry_a_cut_is_refused() {
    let settings = settings_with("transfer.file_list_limit", "3");
    let pair = pair(Faults::default(), &settings).await;
    for index in 0..5 {
        write_file(pair.root.path(), &format!("srv/web-{index}.log"), b"hello");
    }
    let error = pair
        .client
        .listdir(&path("/srv"))
        .await
        .expect_err("the cut listing is refused");
    match &error {
        SftpError::ListingTruncated { shown, limit } => {
            assert_eq!(*shown, 3, "the fault says how many entries were shown");
            assert_eq!(*limit, 3, "the fault says the limit it was cut at");
        }
        other => panic!("the fault is the cut: {other:?}"),
    }
}

/// **An `OPENDIR` the server refuses is the server's refusal, with its code
/// and its message.**
///
/// A refusal is not an answer in the wrong shape, and the sentence has to say
/// which refusal it was: a person can act on `SSH_FX_NO_SUCH_FILE` and cannot
/// act on "expected HANDLE".
#[tokio::test]
async fn a_refused_opendir_is_the_servers_own_sentence() {
    let pair = pair(Faults::default(), &settings()).await;
    let error = pair
        .client
        .opendir(&path("/srv/web-1.log"))
        .await
        .expect_err("the path is a file, and the server refuses to open it as a folder");
    let sentence = error.to_string();
    match error {
        SftpError::Status { code, message } => {
            assert_eq!(
                code,
                StatusCode::Failure,
                "the refusal keeps the protocol's code"
            );
            assert!(
                message.contains("not a directory"),
                "the refusal keeps the server's message: {message:?}"
            );
        }
        other => panic!("the refusal is the server's, not a wrong kind of answer: {other:?}"),
    }
    for wanted in ["SSH_FX_FAILURE", "(4)", "not a directory"] {
        assert!(
            sentence.contains(wanted),
            "the sentence a person reads does not name `{wanted}`: {sentence}"
        );
    }
    assert!(
        !sentence.contains("expected HANDLE"),
        "the sentence still says an answer arrived in the wrong shape: {sentence}"
    );
}

/// The same rule for `open`: a refused file is the server's refusal, not
/// "expected HANDLE, got STATUS".
#[tokio::test]
async fn a_refused_open_is_the_servers_own_sentence() {
    let pair = pair(Faults::default(), &settings()).await;
    let error = pair
        .client
        .open(
            &path("/srv/no-such-file.log"),
            OpenFlags::new(OpenFlags::READ),
            &Attrs::empty(),
        )
        .await
        .expect_err("the file is not there");
    let sentence = error.to_string();
    assert!(
        matches!(error, SftpError::Status { .. }),
        "the refusal is the server's: {error:?}"
    );
    assert!(
        sentence.contains("SSH_FX_NO_SUCH_FILE"),
        "the sentence names the protocol's code: {sentence}"
    );
    assert!(
        !sentence.contains("expected HANDLE"),
        "the sentence still says an answer arrived in the wrong shape: {sentence}"
    );
}

/// `copy-data` copies a file on the server: the bytes equal, and no `READ`
/// or `WRITE` went through the client.
#[tokio::test]
async fn copy_data_copies_on_the_server() {
    let pair = pair(Faults::default(), &settings()).await;
    let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    write_file(pair.root.path(), "srv/web-1.log", &body);
    assert!(
        pair.server.supports("copy-data"),
        "the server advertises it"
    );
    pair.client
        .copy_remote(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect("the copy works");
    let copied = std::fs::read(pair.root.path().join("srv/web-2.log")).expect("the copy is there");
    assert_eq!(copied, body, "the bytes are equal");
    use std::sync::atomic::Ordering;
    assert_eq!(
        pair.stats.copy_data.load(Ordering::SeqCst),
        1,
        "one request"
    );
    assert_eq!(pair.stats.reads.load(Ordering::SeqCst), 0, "no READ");
    assert_eq!(
        pair.stats.writes.load(Ordering::SeqCst),
        0,
        "no WRITE through the client"
    );
}

/// A server that does not offer `copy-data` is told so, and nothing is
/// opened or copied.
#[tokio::test]
async fn copy_data_a_server_does_not_offer_is_refused() {
    let pair = pair(
        Faults {
            no_copy_data: true,
            ..Faults::default()
        },
        &settings(),
    )
    .await;
    write_file(pair.root.path(), "srv/web-1.log", b"one");
    assert!(!pair.server.supports("copy-data"));
    let error = pair
        .client
        .copy_remote(&path("/srv/web-1.log"), &path("/srv/web-2.log"))
        .await
        .expect_err("refused");
    assert!(matches!(error, SftpError::NotAdvertised(_)), "{error:?}");
    assert!(!pair.root.path().join("srv/web-2.log").exists());
}

// ---------------------------------------------------------------------------
// The server that printed instead of speaking SFTP
// ---------------------------------------------------------------------------

/// A server that answers the `sftp` subsystem with **text** is told in
/// words.
///
/// ## The fixture
///
/// The first-hour walk's `ForceCommand`: the server prints a greeting and
/// never speaks the protocol. The bytes that come are prose — and the first
/// four of them are read as the length of a packet, so the client used to
/// say *"the packet declares 1298752370 bytes"*, which is a number a person
/// cannot act on.
///
/// The fault is therefore **typed** (`NotSftp`) and it carries **what the
/// server sent**, cut and sanitised: the greeting is the thing a person can
/// read and act on.
#[tokio::test]
async fn a_server_that_prints_instead_of_speaking_sftp_is_told_in_words() {
    let (client_side, mut server_side) = tokio::io::duplex(CHANNEL);
    // The greeting: what a `ForceCommand` prints before the shell starts.
    let greeting = b"Mini welcome to the test server\r\n";
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let _ = server_side.write_all(greeting).await;
        // The channel stays open: the server is waiting for a person, not
        // for the protocol.
        let _ = tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    });

    let opened = SftpClient::start(client_side, ClientConfig::from_settings(&settings())).await;
    let error = match opened {
        Ok(_) => panic!("the client opened a session with a server that printed"),
        Err(error) => error,
    };
    let SftpError::NotSftp { sample } = &error else {
        panic!("the fault is the typed one: {error:?}");
    };
    assert!(
        sample.starts_with("Mini"),
        "the sample is what the server sent: {sample:?}"
    );
    assert!(
        sample.contains("welcome"),
        "the sample carries the greeting: {sample:?}"
    );
    assert!(
        !sample.contains('\r') && !sample.contains('\n'),
        "the sample is one line: {sample:?}"
    );
    assert!(
        error.to_string().contains("Mini"),
        "the sentence carries the sample too: {error}"
    );
}

/// A server that declares a length above the bound and sends **binary**
/// bytes is still a refusal — not a sentence about a banner.
#[tokio::test]
async fn a_hostile_length_is_still_refused_when_the_bytes_are_not_text() {
    let (client_side, mut server_side) = tokio::io::duplex(CHANNEL);
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        // A length of four gigabytes, and bytes that are not printable.
        let _ = server_side
            .write_all(&[0xff, 0xff, 0xff, 0xff, 0x00, 0x01])
            .await;
        let _ = tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    });

    let opened = SftpClient::start(client_side, ClientConfig::from_settings(&settings())).await;
    let error = match opened {
        Ok(_) => panic!("the client opened a session with a server that sent nonsense"),
        Err(error) => error,
    };
    assert!(
        matches!(error, SftpError::Codec(CodecError::TooLarge { .. })),
        "the refusal is the bound's: {error:?}"
    );
}

/// Answers the handshake of a client on `server_side` by hand and returns
/// the two halves.
async fn fake_handshake(
    server_side: DuplexStream,
) -> (
    tokio::io::ReadHalf<DuplexStream>,
    tokio::io::WriteHalf<DuplexStream>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut read, mut write) = tokio::io::split(server_side);
    let mut length = [0u8; 4];
    read.read_exact(&mut length).await.expect("the init length");
    let mut body = vec![0u8; u32::from_be_bytes(length) as usize];
    read.read_exact(&mut body).await.expect("the init body");
    // SSH_FXP_VERSION (2), version 3, no extensions.
    write
        .write_all(&[0, 0, 0, 5, 2, 0, 0, 0, 3])
        .await
        .expect("the version");
    write.flush().await.expect("flush");
    (read, write)
}

/// A request that is made after the server closed its sending side fails
/// instead of waiting for ever, even with both deadlines off.
#[tokio::test]
async fn a_request_after_the_read_half_is_gone_fails() {
    use tokio::io::AsyncWriteExt;
    let (client_side, server_side) = tokio::io::duplex(CHANNEL);
    let server = tokio::spawn(async move {
        let (read, mut write) = fake_handshake(server_side).await;
        write
            .shutdown()
            .await
            .expect("the server closes its sending side");
        read
    });
    let settings = settings_with_keys(&[
        ("transfer.timeout.idle_ms", "0"),
        ("transfer.timeout.stall_ms", "0"),
    ]);
    let (client, _) = SftpClient::start(client_side, ClientConfig::from_settings(&settings))
        .await
        .expect("the handshake works");
    let _read_half = server.await.expect("the fake server");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let result = tokio::time::timeout(Duration::from_secs(5), client.stat(&path("/a"))).await;
    assert!(
        matches!(result, Ok(Err(_))),
        "the call fails and does not wait: {result:?}"
    );
}

/// A caller that is dropped while its packet is half-written leaves the
/// stream with whole packets only.
#[tokio::test]
async fn a_dropped_request_leaves_no_half_packet() {
    use tokio::io::AsyncReadExt;
    // A channel smaller than the packet: the write blocks half-way.
    let (client_side, server_side) = tokio::io::duplex(64);
    let server = tokio::spawn(fake_handshake(server_side));
    let (client, _) = SftpClient::start(client_side, ClientConfig::from_settings(&settings()))
        .await
        .expect("the handshake works");
    let (mut read, _write) = server.await.expect("the fake server");
    let long = format!("/{}", "a".repeat(1000));
    let timed = tokio::time::timeout(Duration::from_millis(100), client.stat(&path(&long))).await;
    assert!(timed.is_err(), "the caller gave up before the packet left");
    let mut length = [0u8; 4];
    read.read_exact(&mut length).await.expect("the length");
    let mut body = vec![0u8; u32::from_be_bytes(length) as usize];
    tokio::time::timeout(Duration::from_secs(5), read.read_exact(&mut body))
        .await
        .expect("the packet is completed, not cut")
        .expect("the body");
}
