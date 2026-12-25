//! A closed stdout pipe (`emt hosts | head -1`) ends the command quietly:
//! no panic message and no crash report.

#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::process::Stdio;

#[cfg(unix)]
#[test]
fn a_closed_stdout_pipe_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let mut text = String::new();
    for i in 0..400 {
        text.push_str(&format!("Host web-{i}\n  HostName 192.0.2.10\n"));
    }
    std::fs::write(&config, text).unwrap();
    let crashes = dir.path().join("state");
    let mut child = crate::test_profile::cli()
        .args(["hosts", "--ssh-config"])
        .arg(&config)
        .arg("--bookmarks")
        .arg(dir.path().join("b.toml"))
        .arg("--config")
        .arg(dir.path().join("s.toml"))
        .env("HOME", dir.path())
        .env("XDG_STATE_HOME", &crashes)
        .env("XDG_DATA_HOME", &crashes)
        .env("XDG_CONFIG_HOME", dir.path().join("cfg"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");
    // Close the read end at once, as `head` does after its first line.
    drop(child.stdout.take());
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    child.wait().unwrap();
    assert!(!err.contains("panicked"), "a panic was printed: {err}");
    assert!(!err.contains("Broken pipe"), "{err}");
    let found: Vec<_> = walk(dir.path())
        .into_iter()
        .filter(|p| p.to_string_lossy().contains("crash"))
        .collect();
    assert!(found.is_empty(), "a crash report was written: {found:?}");
}

#[cfg(unix)]
fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            out.push(path.clone());
            if path.is_dir() {
                out.extend(walk(&path));
            }
        }
    }
    out
}

// ── The same claim on Windows ───────────────────────────────────────────────
//
// Windows has no SIGPIPE, so the Unix mechanism above does nothing here. The
// Windows mechanism is the crash hook (`emuterra_core::crash::install`), which
// recognizes a closed-pipe print failure and ends the process quietly. That hook
// is behind the `trust` feature (the shipped build has it; the fast default
// build does not link `emuterra-core`), so this leg is compiled only with
// `trust` — it tests the shipped mechanism. Before the fix the hook only
// matched the Unix words "Broken pipe", so the Windows message ("The pipe is
// being closed. (os error 232)") slipped through: `emt hosts |
// Select-Object -First 1` panicked with exit 101. This is the red test for that
// defect; the fix recognizes the Windows error codes and the hook ends the
// process quietly with its established exit code 1.
#[cfg(all(windows, feature = "trust"))]
#[test]
fn a_closed_stdout_pipe_is_quiet_on_windows() {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;

    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    // Far more output than a pipe buffer holds, so the child is still writing
    // when the read end closes — the broken pipe is deterministic, not a race.
    let mut text = String::new();
    for i in 0..5000 {
        text.push_str(&format!("Host web-{i}\n  HostName 192.0.2.10\n"));
    }
    std::fs::write(&config, text).unwrap();
    let mut child = crate::test_profile::cli()
        .args(["hosts", "--ssh-config"])
        .arg(&config)
        .arg("--bookmarks")
        .arg(dir.path().join("b.toml"))
        .arg("--config")
        .arg(dir.path().join("s.toml"))
        .arg("--vault")
        .arg(dir.path().join("v.dat"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("emuterra starts");

    // Read the first line (the child is up and writing), then close the read
    // end while ~150 KB still has to go — exactly what `Select-Object -First 1`
    // does to a native command.
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    stdout.read_line(&mut first).unwrap();
    drop(stdout);

    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let status = child.wait().unwrap();
    assert!(
        !err.contains("panicked"),
        "a panic was printed on a closed pipe: {err}"
    );
    assert_eq!(
        status.code(),
        Some(1),
        "a closed stdout pipe must end quietly with the crash hook's exit code \
         1, not a panic; stderr: {err}"
    );
}
