//! The SCP transfers against the in-process SSH server in its **streaming**
//! shell mode: `scp -t` / `scp -f` (the real binary) run as a live two-way pipe.

#![cfg(unix)]

use crate::support::scp_fixture;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use emuterra_core::scp::ScpBackend;
use emuterra_core::sftp::SftpFault;
use scp_fixture::fixture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn a_streaming_exec_is_a_live_two_way_pipe() {
    let f = fixture("pipe");
    // Each answer is read before the next line is sent: a buffered server
    // (input until EOF) would deadlock here.
    let mut stream = f
        .runtime
        .block_on(
            f.channels
                .open_exec("read a; echo got:$a; read b; echo got:$b; echo $HOME"),
        )
        .expect("open_exec");
    let home = f.home.to_string_lossy().into_owned();
    f.runtime.block_on(async {
        let mut buf = [0u8; 64];
        stream.write_all(b"one\n").await.unwrap();
        stream.flush().await.unwrap();
        let n = stream.read(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"got:one\n");
        stream.write_all(b"two\n").await.unwrap();
        stream.flush().await.unwrap();
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).await.unwrap();
        assert_eq!(
            String::from_utf8(rest).unwrap(),
            format!("got:two\n{home}\n")
        );
    });
}

const MTIME: u64 = 1_700_000_000;

fn local_file(path: &Path, bytes: &[u8], mode: u32) {
    std::fs::write(path, bytes).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(MTIME))
        .unwrap();
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

fn mtime_of(path: &Path) -> u64 {
    std::fs::metadata(path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn round_trip_of_a_big_file_and_an_empty_one() {
    let f = fixture("roundtrip");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let mut backend = ScpBackend::new(f.channels.clone());
    for (name, len, mode) in [("big.bin", 10 * 1024 * 1024, 0o640), ("empty", 0, 0o600)] {
        let src = local.join(name);
        let bytes = pattern(len);
        local_file(&src, &bytes, mode);
        let remote = f.root.join(name);
        backend
            .scp_upload(&src, &remote.to_string_lossy(), &format!("up-{name}"))
            .unwrap();
        assert_eq!(std::fs::read(&remote).unwrap(), bytes, "{name} uploaded");
        assert_eq!(
            std::fs::metadata(&remote).unwrap().permissions().mode() & 0o777,
            mode
        );
        assert_eq!(mtime_of(&remote), MTIME);

        let back = local.join(format!("{name}.back"));
        backend
            .scp_download(&remote.to_string_lossy(), &back, &format!("down-{name}"))
            .unwrap();
        assert_eq!(std::fs::read(&back).unwrap(), bytes, "{name} downloaded");
        assert_eq!(
            std::fs::metadata(&back).unwrap().permissions().mode() & 0o777,
            mode
        );
        assert_eq!(mtime_of(&back), MTIME);
    }
    // No part file is left on either side.
    assert_eq!(names(&f.root), vec!["big.bin", "empty"]);
    assert!(names(&local).iter().all(|n| !n.contains("emuterra-part")));
}

#[test]
fn a_cut_upload_leaves_only_the_part_file() {
    let f = fixture("cut");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let src = local.join("cut.bin");
    local_file(&src, &pattern(4 * 1024 * 1024), 0o644);
    let mut backend = ScpBackend::new(f.channels.clone()).with_cut_after(1024 * 1024);
    let remote = f.root.join("cut.bin");
    let err = backend
        .scp_upload(&src, &remote.to_string_lossy(), "cut-1")
        .unwrap_err();
    assert!(matches!(err, SftpFault::Other(_)), "{err:?}");
    assert!(!remote.exists(), "the final name must not exist");
    let left = names(&f.root);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].starts_with("cut.bin.emuterra-part-"), "{left:?}");
}

#[test]
fn a_server_error_reply_becomes_a_fault_with_its_text() {
    let f = fixture("denied");
    // A directory we just made is owned by our own effective user.
    if std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&f.root).unwrap()) == 0 {
        eprintln!("skipped: root ignores directory permissions");
        return;
    }
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let src = local.join("a.txt");
    local_file(&src, b"data", 0o644);
    let locked = f.root.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut backend = ScpBackend::new(f.channels.clone());
    let err = backend
        .scp_upload(&src, &locked.join("a.txt").to_string_lossy(), "denied-1")
        .unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    match err {
        SftpFault::Refused(text) => assert!(text.contains("Permission denied"), "{text}"),
        other => panic!("expected the server's text, got {other:?}"),
    }
    assert!(names(&locked).is_empty());
}

#[test]
fn a_missing_remote_file_is_refused_with_the_servers_text() {
    let f = fixture("missing");
    let dest = f.root.parent().unwrap().join("out.bin");
    let mut backend = ScpBackend::new(f.channels.clone());
    let err = backend
        .scp_download(&f.root.join("nope").to_string_lossy(), &dest, "missing-1")
        .unwrap_err();
    match err {
        SftpFault::Refused(text) => assert!(text.contains("No such file"), "{text}"),
        other => panic!("expected the server's text, got {other:?}"),
    }
    assert!(!dest.exists());
}

#[test]
fn resume_is_refused_in_words() {
    let f = fixture("resume");
    let backend = ScpBackend::new(f.channels.clone());
    match backend.resume() {
        Err(SftpFault::Other(text)) => assert!(text.contains("cannot resume")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_cancelled_upload_leaves_only_the_part_file_and_a_cancelled_download_leaves_nothing() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let f = fixture("cancel");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let src = local.join("c.bin");
    local_file(&src, &pattern(4 * 1024 * 1024), 0o644);
    let flag = Arc::new(AtomicBool::new(true));
    let mut backend = ScpBackend::new(f.channels.clone()).with_cancel(flag.clone());
    let remote = f.root.join("c.bin");
    let err = backend
        .scp_upload(&src, &remote.to_string_lossy(), "cancel-1")
        .unwrap_err();
    assert!(err.sentence().contains("cancelled"), "{err:?}");
    assert!(!remote.exists(), "the final name must not exist");
    let left = names(&f.root);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].starts_with("c.bin.emuterra-part-"), "{left:?}");

    // A download: put the file there first (flag down), then cancel.
    flag.store(false, Ordering::Relaxed);
    backend
        .scp_upload(&src, &remote.to_string_lossy(), "cancel-2")
        .unwrap();
    flag.store(true, Ordering::Relaxed);
    let back = local.join("c.back");
    let err = backend
        .scp_download(&remote.to_string_lossy(), &back, "cancel-3")
        .unwrap_err();
    assert!(err.sentence().contains("cancelled"), "{err:?}");
    assert!(!back.exists());
    assert!(
        names(&local).iter().all(|n| !n.contains("emuterra-part")),
        "the local part file is removed: {:?}",
        names(&local)
    );
}

#[test]
fn a_multi_chunk_upload_and_download_report_increasing_progress() {
    use std::sync::{Arc, Mutex};
    let f = fixture("progress");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let src = local.join("p.bin");
    local_file(&src, &pattern(200 * 1024), 0o644);
    let seen = Arc::new(Mutex::new(Vec::<u64>::new()));
    let sink = Arc::clone(&seen);
    let mut backend = ScpBackend::new(f.channels.clone())
        .with_progress(Arc::new(move |done| sink.lock().unwrap().push(done)));
    let remote = f.root.join("p.bin");
    backend
        .scp_upload(&src, &remote.to_string_lossy(), "prog-1")
        .unwrap();
    {
        let up = seen.lock().unwrap();
        assert!(up.len() > 1, "{up:?}");
        assert!(up.windows(2).all(|w| w[0] < w[1]), "{up:?}");
        assert_eq!(*up.last().unwrap(), 200 * 1024);
    }
    seen.lock().unwrap().clear();
    backend
        .scp_download(&remote.to_string_lossy(), &local.join("p.back"), "prog-2")
        .unwrap();
    let down = seen.lock().unwrap();
    assert!(
        down.windows(2).all(|w| w[0] < w[1]) && !down.is_empty(),
        "{down:?}"
    );
    assert_eq!(*down.last().unwrap(), 200 * 1024);
}

/// A local file symlink as the final component cannot redirect an SCP download
/// outside the destination.
#[test]
fn a_local_symlink_file_cannot_redirect_a_download() {
    let f = fixture("symlink-file");
    let local = f.root.parent().unwrap().join("local");
    let outside = f.root.parent().unwrap().join("outside");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, b"untouched").unwrap();
    let link = local.join("link.txt");
    std::os::unix::fs::symlink(&victim, &link).unwrap();
    let remote = f.root.join("from-server.txt");
    std::fs::write(&remote, b"from the server").unwrap();

    let mut backend = ScpBackend::new(f.channels.clone());
    let error = backend
        .scp_download(&remote.to_string_lossy(), &link, "sym-1")
        .unwrap_err();
    assert!(
        !error.sentence().is_empty(),
        "the refusal names the reason: {error:?}"
    );
    assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    assert!(
        names(&local)
            .iter()
            .all(|name| !name.contains("emuterra-part")),
        "no part file is left: {:?}",
        names(&local)
    );
}

/// An SCP folder download cannot follow a local directory symlink out of the
/// chosen folder; the other file of the same tree is still planned.
#[test]
fn a_local_symlink_directory_cannot_redirect_a_download() {
    let f = fixture("symlink-dir");
    let remote = f.root.join("tree");
    std::fs::create_dir_all(remote.join("dir")).unwrap();
    std::fs::write(remote.join("dir").join("file.txt"), b"from the server").unwrap();
    std::fs::write(remote.join("keep.txt"), b"kept").unwrap();
    let local = f.root.parent().unwrap().join("local");
    let outside = f.root.parent().unwrap().join("outside");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, local.join("dir")).unwrap();

    let queued = emuterra_core::transfer::QueuedTransfer {
        source: remote.to_string_lossy().into_owned(),
        destination: local.to_string_lossy().into_owned(),
        is_folder: true,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    };
    let planned = emuterra_core::scp::run::plan(
        &f.channels,
        emuterra_core::transfer::Direction::Download,
        std::slice::from_ref(&queued),
    );

    assert!(
        !planned.refusals.is_empty(),
        "the linked entry is refused: {:?}",
        planned.refusals
    );
    assert!(
        planned.jobs.iter().any(|job| job.name == "keep.txt"),
        "the other file of the tree is still planned: {:?}",
        planned.jobs
    );
    assert!(
        !planned
            .jobs
            .iter()
            .any(|job| job.local.starts_with(local.join("dir"))),
        "nothing is planned below the link: {:?}",
        planned.jobs
    );
    assert!(!outside.join("file.txt").exists());
}
