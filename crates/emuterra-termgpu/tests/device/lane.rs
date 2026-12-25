//! The device lane's fixtures, run inside the `device` grouped target
//! (`tests/device/main.rs`): the takeover rules of `ci/lib-device-lock.sh`,
//! checked against a throw-away lock directory.
//!
//! These tests do not take a GPU device — the lane is a **file-system rule**
//! about processes waiting for one another, and the fixtures answer about it
//! directly. Nothing here sets process environment: `try_take` reads the
//! timing from its argument, and `hold_for_process`'s env handling is the
//! gate's own subject (`ci/test.sh --device-lock-self-check`).

use emuterra_termgpu::device_lane;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "emuterra-device-lane-test-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_free_lane_is_taken_and_named() {
    let dir = scratch("free");
    let lane = device_lane::try_take(&dir, 45)
        .expect("the lane can be taken")
        .expect("nobody holds it");
    let holder = std::fs::read_to_string(dir.join("holder")).expect("the holder file");
    assert!(holder.contains(&format!("pid={}\n", std::process::id())));
    assert!(holder.contains("beat="));
    assert!(holder.contains("since="));
    lane.release();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_second_holder_waits_behind_the_first() {
    let dir = scratch("serial");
    let lane = device_lane::try_take(&dir, 45)
        .expect("the lane can be taken")
        .expect("nobody holds it");
    // The same rules bash reads: a live holder with a fresh beat is **not**
    // convicted, and the caller gets "somebody else holds it" — a None, not
    // an error, because the wait is the normal answer, not the failure.
    let other = device_lane::try_take(&dir, 45).expect("the lock reads");
    assert!(other.is_none(), "a live holder must not be taken over");
    drop(lane);
    let again = device_lane::try_take(&dir, 45)
        .expect("the lane can be retaken")
        .expect("the first holder released it");
    drop(again);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_stale_lock_is_taken_over() {
    let dir = scratch("stale");
    std::fs::create_dir_all(&dir).expect("the fixture lock dir");
    // A holder that is gone: a pid that cannot be alive (the fixture's own
    // pid, reaped before this line — 9 digits is outside any pid a Windows
    // machine hands out either), and a beat 300 s in the past.
    std::fs::write(
        dir.join("holder"),
        "pid=999999999\nwinpid=999999999\nname=ghost\nsince=1\nbeat=1\n",
    )
    .expect("the fixture holder");
    let convicted = device_lane::try_take(&dir, 45).expect("the lock reads");
    assert!(
        convicted.is_none(),
        "conviction clears the lock, it does not take it"
    );
    let lane = device_lane::try_take(&dir, 45)
        .expect("the lane can be taken after the takeover")
        .expect("the stale holder was cleared");
    lane.release();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_silent_beat_convicts_even_a_live_pid() {
    let dir = scratch("silent");
    std::fs::create_dir_all(&dir).expect("the fixture lock dir");
    // This process's own live pid with a beat that fell silent: only the
    // heartbeat can convict it, and it must — this is the rule a killed
    // holder of another language's namespace is judged by.
    std::fs::write(
        dir.join("holder"),
        format!(
            "pid={}\nwinpid={}\nname=quiet\nsince=1\nbeat=1\n",
            std::process::id(),
            std::process::id()
        ),
    )
    .expect("the fixture holder");
    let convicted = device_lane::try_take(&dir, 45).expect("the lock reads");
    assert!(convicted.is_none());
    assert!(
        !dir.join("holder").exists() || device_lane::try_take(&dir, 45).unwrap().is_some(),
        "the convicted lock must be takeable"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_live_beat_outranks_the_pid_an_exec_handoff_left_behind() {
    // The shape measured: a bash holder acquires the lane and then **execs**
    // another program, so the recorded `winpid` names a process that is gone
    // while the holder's heartbeat keeps rewriting `beat`. The old rule let
    // the dead pid convict this holder once `since` passed 10 s, and a device
    // test ran **beside a beating holder** on the GPU. A live beat is the
    // holder's own evidence of life: it is never stale.
    let dir = scratch("exec-handoff");
    std::fs::create_dir_all(&dir).expect("the fixture lock dir");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock")
        .as_secs();
    std::fs::write(
        dir.join("holder"),
        format!(
            "pid=999999999\nwinpid=999999999\nname=exec-holder\nsince={}\nbeat={}\n",
            now - 60,
            now,
        ),
    )
    .expect("the fixture holder");
    let held = device_lane::try_take(&dir, 45).expect("the lock reads");
    assert!(held.is_none(), "a waiting caller does not take the lane");
    assert!(
        dir.join("holder").exists(),
        "a beating holder's lock must survive a reader whose pid view is gone"
    );
    // And the same lock is still convictable the honest way: when the beat
    // itself falls silent, the heartbeat's rule — not the pid's — clears it.
    std::fs::write(
        dir.join("holder"),
        format!(
            "pid=999999999\nwinpid=999999999\nname=exec-holder\nsince={}\nbeat={}\n",
            now - 360,
            now - 300,
        ),
    )
    .expect("the silent-beat fixture holder");
    let convicted = device_lane::try_take(&dir, 45).expect("the lock reads");
    assert!(
        convicted.is_none(),
        "conviction clears the lock, it does not take it"
    );
    assert!(
        !dir.exists(),
        "the silent hand-off holder's lock is cleared"
    );
    let lane = device_lane::try_take(&dir, 45)
        .expect("the lane can be taken after the takeover")
        .expect("the silent holder was cleared");
    lane.release();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_holder_format_is_the_five_lines_bash_reads() {
    let dir = scratch("format");
    let lane = device_lane::try_take(&dir, 45)
        .expect("the lane can be taken")
        .expect("nobody holds it");
    let text = std::fs::read_to_string(dir.join("holder")).expect("the holder file");
    let keys: Vec<&str> = text
        .lines()
        .map(|l| l.split('=').next().unwrap_or(""))
        .collect();
    assert_eq!(keys, vec!["pid", "winpid", "name", "since", "beat"]);
    // And bash's reader, verbatim: `sed -n 's/^pid=//p'` answers a number.
    let pid_line = text.lines().find(|l| l.starts_with("pid=")).expect("pid=");
    let pid: u64 = pid_line
        .strip_prefix("pid=")
        .and_then(|v| v.trim().parse().ok())
        .expect("pid parses");
    assert_eq!(pid, u64::from(std::process::id()));
    lane.release();
    std::fs::remove_dir_all(&dir).ok();
}
