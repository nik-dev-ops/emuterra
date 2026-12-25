//! The design's stability loop: **200 sessions, opened and closed 50×, with no
//! leak of file descriptors or handles**. **200 sessions, opened and closed 50×,
//! with no leak of file descriptors or handles**.
//!
//! ## Why this is a test and not a script
//!
//! The thing being measured — "does opening and closing a session leak a
//! descriptor" — only exists in a process that opens and closes sessions. A shell
//! script would have to be a second implementation of "open a session", and then
//! it would measure the script's idea of opening one. The loop belongs next to the
//! code it exercises.
//!
//! ## The count is read from the OS, never assumed
//!
//! * Linux: the entries in `/proc/self/fd`.
//! * Windows: `GetProcessHandleCount`.
//! * Anything else: the test **skips with the reason** and prints it. A test that
//!   reports `0` on a platform it cannot measure is a passing lie, and a lie that
//!   grows more convincing the longer it sits.
//!
//! ## Why there is a warm-up
//!
//! The baseline is taken after a few cycles, not before the first one. A first
//! open allocates — the config file is read into memory, the resolver's structures
//! are grown, the allocator takes its first arena — and that is **not a leak**: it
//! happens once. Measuring from before the first open would charge a one-time cost
//! to the leak count, and the number would be about `malloc` rather than about
//! anything this crate does.

use std::path::{Path, PathBuf};

/// The design's numbers, and the budget row's own wording: "200 ×
/// open/close". "200 × open/close".
const SESSIONS: usize = 200;
/// **`CYCLES` is 200, not 50.** A shorter loop cannot show a per-cycle leak:
/// it cannot distinguish "no leak" from "a leak too small to see in this many
/// cycles". 200 × 200 = 40 000 operations.
/// many cycles". 200 × 200 = 40 000 operations.
const CYCLES: usize = 200;
/// The band, and the `cli_fd_delta_max` / `cli_fd_delta_min`
/// rows.
const BAND: i64 = 5;

/// The open descriptors this process holds, or `None` on a platform that cannot say.
///
/// The counting itself is `emuterra_ptyx::descriptor_count`, because it needs
/// `unsafe` and this crate sets `unsafe_code = "forbid"`.
fn read_count() -> Option<u64> {
    emuterra_ptyx::descriptor_count()
}

/// A `.ssh/config` with `SESSIONS` hosts and a bookmarks file beside it.
fn write_inputs(dir: &Path) -> (PathBuf, PathBuf) {
    let ssh = dir.join(".ssh");
    std::fs::create_dir_all(&ssh).expect("the scratch directory");
    let mut config = String::new();
    for i in 0..SESSIONS {
        config.push_str(&format!(
            "Host bench-{i}\n  HostName 10.0.{}.{}\n  User bench\n  Port 22\n",
            (i / 250) % 250,
            i % 250
        ));
    }
    let config_path = ssh.join("config");
    std::fs::write(&config_path, config).expect("the config is written");

    let mut bookmarks = String::from("schema = 1\n");
    for i in 0..SESSIONS {
        bookmarks.push_str(&format!(
            "[[bookmark]]\nname = \"bench-{i}\"\nhost = \"10.0.0.{i}\"\nuser = \"bench\"\n"
        ));
    }
    let bookmarks_path = dir.join("bookmarks.toml");
    std::fs::write(&bookmarks_path, bookmarks).expect("the bookmarks are written");
    (config_path, bookmarks_path)
}

/// One "open a session and close it" over **every** alias.
///
/// This is the real path the CLI takes: parse the config, resolve each alias, then
/// read the bookmark store. A loop that only parsed would not touch the second
/// file, and the leak it was looking for could be in either.
fn open_and_close_all(config: &Path, bookmarks: &Path) {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    let opts = emuterra_sshconf::ResolveOpts::new(config.parent().unwrap());
    for i in 0..SESSIONS {
        let _ = emuterra_sshconf::resolve_with(&parsed, &format!("bench-{i}"), &opts);
    }
    // Opened and dropped inside the function, which is the whole point: what is
    // measured is what survives the drop.
    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks.to_path_buf());
    let _ = store.load();
    drop(store);
}

#[test]
fn opening_and_closing_sessions_leaks_no_descriptors() {
    let Some(maybe_count) = read_count() else {
        eprintln!(
            "skipped: no way to count descriptors or handles on this platform, and \\
             reporting 0 would be a passing lie"
        );
        return;
    };

    let dir = tempfile::tempdir().expect("a scratch directory");
    let (config, bookmarks) = write_inputs(dir.path());

    // The warm-up. Five cycles is enough for a first open to have paid for
    // everything it allocates once.
    for _ in 0..5 {
        open_and_close_all(&config, &bookmarks);
    }
    let _ = maybe_count;
    let baseline = read_count().expect("counted once, so it counts again");

    for _ in 0..CYCLES {
        open_and_close_all(&config, &bookmarks);
    }
    let candidate = read_count().expect("counted once, so it counts again");

    let delta = candidate as i64 - baseline as i64;
    println!("FD-LOOP baseline={baseline} candidate={candidate} delta={delta}");
    println!(
        "FD-LOOP cycles={} sessions={} operations={}",
        CYCLES,
        SESSIONS,
        CYCLES * SESSIONS
    );

    assert!(
        delta.abs() <= BAND,
        "{SESSIONS} sessions opened and closed {CYCLES} times changed the descriptor \\
         count by {delta}, outside the band of +/-{BAND}: \\
         baseline={baseline} candidate={candidate}"
    );
}
