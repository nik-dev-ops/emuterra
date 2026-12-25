//! `sftp.mode` against the in-process server whose SFTP subsystem is
//! **refused** (the fixture serves no subsystem) and whose shell is the
//! streaming exec mode: `auto` falls back to SCP and lists; `sftp` fails with
//! the refusal; a plan of files and a folder runs one by one over SCP.

#![cfg(unix)]

use crate::support::scp_fixture;

use emuterra_core::scp::run::{plan, run_job};
use emuterra_core::scp::{choose, ScpBackend, ScpFiles, SftpMode, Way};
use emuterra_core::sftp::{open_sftp_stream_over, DirectoryLister};
use emuterra_core::transfer::{Direction, QueuedTransfer};
use scp_fixture::fixture;

#[test]
fn the_refused_subsystem_is_its_own_error() {
    let f = fixture("mode-refused");
    let error = open_sftp_stream_over(&f.channels, true).expect_err("the subsystem is refused");
    assert!(error.is_subsystem_refused(), "{error}");
}

#[test]
fn auto_falls_back_to_scp_and_lists() {
    let f = fixture("mode-auto");
    std::fs::write(f.root.join("hello.txt"), b"hi").unwrap();
    let way = choose(SftpMode::Auto, || open_sftp_stream_over(&f.channels, true)).unwrap();
    assert!(matches!(way, Way::Scp { fell_back: true }));
    let mut files = ScpFiles::over(f.channels.clone());
    let listing = files.list(f.root.to_str().unwrap()).unwrap();
    assert!(listing.entries.iter().any(|e| e.name == "hello.txt"));
}

#[test]
fn sftp_mode_fails_with_the_refusal_and_does_not_fall_back() {
    let f = fixture("mode-sftp");
    let error = match choose(SftpMode::Sftp, || open_sftp_stream_over(&f.channels, true)) {
        Err(error) => error,
        Ok(_) => panic!("sftp mode must not fall back"),
    };
    assert!(error.is_subsystem_refused());
}

#[test]
fn scp_mode_does_not_ask_for_sftp() {
    let f = fixture("mode-scp");
    let mut asked = false;
    let way = choose(SftpMode::Scp, || {
        asked = true;
        open_sftp_stream_over(&f.channels, true)
    })
    .unwrap();
    assert!(!asked);
    assert!(matches!(way, Way::Scp { fell_back: false }));
}

#[test]
fn a_plan_of_a_file_and_a_folder_runs_one_by_one_both_ways() {
    let f = fixture("mode-plan");
    let local = f.root.parent().unwrap().join("local");
    std::fs::create_dir_all(local.join("tree/sub")).unwrap();
    std::fs::write(local.join("one.bin"), vec![7u8; 70_000]).unwrap();
    std::fs::write(local.join("tree/a.txt"), b"alpha").unwrap();
    std::fs::write(local.join("tree/sub/b.txt"), b"").unwrap();
    let remote = f.root.to_str().unwrap().to_string();
    let up = [
        QueuedTransfer {
            source: local.join("one.bin").to_string_lossy().into_owned(),
            destination: format!("{remote}/one.bin"),
            is_folder: false,
            // A **copy replaces what is there** — the rule the file had before
            // a collision policy existed, and the one these rows are about: this test asks
            // which **channel** a folder and a file take, not what a collision
            // does.
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        },
        QueuedTransfer {
            source: local.join("tree").to_string_lossy().into_owned(),
            destination: format!("{remote}/tree"),
            is_folder: true,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        },
        QueuedTransfer {
            source: local.join("missing").to_string_lossy().into_owned(),
            destination: format!("{remote}/missing"),
            is_folder: false,
            conflict: emuterra_core::transfer::ConflictRule::Overwrite,
        },
    ];
    let planned = plan(&f.channels, Direction::Upload, &up);
    assert_eq!(planned.jobs.len(), 3, "{planned:?}");
    assert_eq!(planned.refusals.len(), 1);
    assert_eq!(planned.refusals[0].0, 2);
    let mut backend = ScpBackend::new(f.channels.clone());
    for (i, job) in planned.jobs.iter().enumerate() {
        run_job(
            &mut backend,
            &f.channels,
            Direction::Upload,
            job,
            &format!("up-{i}"),
        )
        .unwrap();
    }
    assert_eq!(std::fs::read(f.root.join("tree/a.txt")).unwrap(), b"alpha");
    assert_eq!(
        std::fs::metadata(f.root.join("tree/sub/b.txt"))
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        std::fs::metadata(f.root.join("one.bin")).unwrap().len(),
        70_000
    );

    let back = local.join("back");
    let down = [QueuedTransfer {
        source: format!("{remote}/tree"),
        destination: back.to_string_lossy().into_owned(),
        is_folder: true,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    }];
    let planned = plan(&f.channels, Direction::Download, &down);
    assert_eq!(planned.jobs.len(), 2, "{planned:?}");
    for (i, job) in planned.jobs.iter().enumerate() {
        run_job(
            &mut backend,
            &f.channels,
            Direction::Download,
            job,
            &format!("dn-{i}"),
        )
        .unwrap();
    }
    assert_eq!(std::fs::read(back.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::metadata(back.join("sub/b.txt")).unwrap().len(), 0);
}
