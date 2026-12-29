//! Runs the server scripts with a local POSIX `sh` over a temporary
//! directory, for the tests of what they do to the files. On Windows that is
//! the shell Git ships.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The shell, or `None` (with a message) when the machine has none.
pub(crate) fn find() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("sh"), PathBuf::from("/bin/sh")];
    if let Some(programs) = std::env::var_os("ProgramFiles") {
        candidates.push(Path::new(&programs).join("Git/bin/sh.exe"));
    }
    let found = candidates.into_iter().find(|sh| {
        Command::new(sh)
            .args(["-c", "exit 0"])
            .status()
            .is_ok_and(|s| s.success())
    });
    if found.is_none() {
        eprintln!("skipped: there is no POSIX sh on this machine");
    }
    found
}

/// A path as the shell takes it.
pub(crate) fn posix(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Runs `script` under `home` with `stdin`.
pub(crate) fn run(sh: &Path, home: &Path, script: &str, stdin: &[u8]) -> Output {
    let mut child = Command::new(sh)
        .args(["-c", script])
        .env("HOME", posix(home))
        // Lets the Windows shell make and follow links without privileges.
        .env("MSYS", "winsymlinks:lnk")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sh starts");
    let mut input = child.stdin.take().expect("piped stdin");
    let bytes = stdin.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = input.write_all(&bytes);
    });
    let output = child.wait_with_output().expect("sh ends");
    let _ = writer.join();
    output
}
