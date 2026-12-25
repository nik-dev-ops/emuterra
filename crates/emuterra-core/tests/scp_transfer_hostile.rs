//! A hostile `scp -f`: the "server" answers with `C0644 5 ../evil`. The
//! downloader must refuse it and write nothing outside the destination.
//! Its own test binary, because it puts a fake `scp` first on `PATH`.

#![cfg(unix)]

#[path = "support/scp_fixture.rs"]
mod scp_fixture;

use std::os::unix::fs::PermissionsExt;

use emuterra_core::scp::ScpBackend;
use emuterra_core::sftp::SftpFault;
use scp_fixture::fixture;

#[test]
fn a_hostile_download_header_is_refused_and_nothing_is_written() {
    let base = std::env::temp_dir().join(format!("emuterra-scp-fake-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("scp");
    std::fs::write(
        &fake,
        "#!/bin/sh\nprintf 'C0644 5 ../evil\\nhello\\0'\nsleep 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Before the fixture starts: the server's shell inherits this PATH. This
    // binary has the one test, so nothing races with it.
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    std::env::set_var("PATH", path);

    let f = fixture("hostile");
    let out = f.root.parent().unwrap().join("dest");
    std::fs::create_dir_all(&out).unwrap();
    let dest = out.join("file.bin");
    let mut backend = ScpBackend::new(f.channels.clone());
    let err = backend
        .scp_download("/anything", &dest, "hostile-1")
        .unwrap_err();
    match err {
        SftpFault::Other(text) => assert!(text.contains("unsafe file name"), "{text}"),
        other => panic!("{other:?}"),
    }
    assert!(!dest.exists());
    assert!(
        std::fs::read_dir(&out).unwrap().next().is_none(),
        "dest dir untouched"
    );
    assert!(!out.parent().unwrap().join("evil").exists());
    assert!(!out.join("..").join("evil").exists());
    let _ = std::fs::remove_dir_all(&base);
}
