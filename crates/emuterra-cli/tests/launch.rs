//! `emt launch` — the launcher with a fake window.
//!
//! **Both platforms run this file.** The launcher is a Windows product — the
//! staged update is swapped in on the next start and rolled back when the new
//! build never draws — and the fixture used to be a `sh` script behind
//! `#![cfg(unix)]`, which meant the swap and the rollback had never once been
//! executed on the platform they ship on. The fake window is now whatever the
//! platform can start: a `#!/bin/sh` script on Unix, a `.cmd` batch file on
//! Windows, with the same three bodies and the same three answers.
//!
//! Every fixture is a temporary directory; nothing touches the network. The
//! script gets the update root as its first argument.
//!
//! - armed + the build writes the marker -> kept, the previous is not started;
//! - armed + the build crashes before the marker -> rolled back and the
//!   previous build started once;
//! - nothing armed -> the window just runs and its exit code is returned.

#![cfg(feature = "trust")]

use emuterra_cli::cmd_launch::launch_with;
use emuterra_update::manifest::{Artefact, Version};
use emuterra_update::verify::sha256_hex;
use emuterra_update::Staging;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const NAME: &str = "emuterra-gui-1.3.0";

/// The window's own file name.
///
/// A Unix exec needs no extension; Windows starts a script through `cmd.exe`
/// only when the name says it is one, and `CreateProcess` answers a name without
/// an extension as an `.exe`.
#[cfg(windows)]
const GUI: &str = "emuterra-gui.cmd";
#[cfg(not(windows))]
const GUI: &str = "emuterra-gui";

/// The previous build: it says it ran, once per start, and ends cleanly.
#[cfg(windows)]
const OLD: &str = "@echo off\r\n>>\"%~1\\old-ran\" echo ran\r\nexit /b 0\r\n";
#[cfg(not(windows))]
const OLD: &str = "#!/bin/sh\necho ran >> \"$1/old-ran\"\nexit 0\n";

/// A new build that reaches its first frame.
#[cfg(windows)]
const GOOD_NEW: &str = "@echo off\r\ntype nul > \"%~1\\first-frame\"\r\nexit /b 0\r\n";
#[cfg(not(windows))]
const GOOD_NEW: &str = "#!/bin/sh\ntouch \"$1/first-frame\"\nexit 0\n";

/// A new build that dies before it draws.
#[cfg(windows)]
const CRASHING_NEW: &str = "@echo off\r\nexit /b 3\r\n";
#[cfg(not(windows))]
const CRASHING_NEW: &str = "#!/bin/sh\nexit 3\n";

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    gui: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("updates");
        fs::create_dir_all(&root).unwrap();
        let gui = dir.path().join(GUI);
        fs::write(&gui, OLD).unwrap();
        make_exec(&gui);
        Fixture {
            _dir: dir,
            root,
            gui,
        }
    }

    fn stage(&self, script: &str) {
        let entry = Artefact {
            name: NAME.to_string(),
            url: format!("https://example.invalid/{NAME}"),
            size: script.len() as u64,
            sha256: sha256_hex(script.as_bytes()),
        };
        Staging::new(&self.root, &self.gui)
            .stage(&Version::parse("1.3.0").unwrap(), &entry, script.as_bytes())
            .expect("staged");
    }

    fn launch(&self) -> emuterra_cli::cmd_launch::Launched {
        let args = vec![self.root.display().to_string()];
        launch_with(&self.root, &self.gui, &args, true, Duration::from_secs(30)).expect("launch")
    }

    fn old_runs(&self) -> usize {
        fs::read_to_string(self.root.join("old-ran"))
            .map(|t| t.lines().filter(|line| !line.trim().is_empty()).count())
            .unwrap_or(0)
    }
}

/// A staged script is only a *program* on Unix once the bit is set; Windows
/// asks nothing of the file but its extension.
#[cfg(unix)]
fn make_exec(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(not(unix))]
fn make_exec(_p: &Path) {}

#[test]
fn armed_and_the_marker_appears_keeps_the_new_build() {
    let f = Fixture::new();
    f.stage(GOOD_NEW);
    let done = f.launch();
    assert!(done.swapped && !done.rolled_back);
    assert_eq!(done.code, 0);
    assert_eq!(fs::read_to_string(&f.gui).unwrap(), GOOD_NEW);
    assert_eq!(f.old_runs(), 0, "the previous build is not started");
    assert!(!f.root.join("rollback.pending").exists(), "decided once");
}

#[test]
fn armed_and_a_crash_before_the_marker_rolls_back_and_starts_the_previous() {
    let f = Fixture::new();
    f.stage(CRASHING_NEW);
    let done = f.launch();
    assert!(done.swapped && done.rolled_back);
    assert_eq!(done.code, 0, "the previous build's exit code");
    assert_eq!(fs::read_to_string(&f.gui).unwrap(), OLD);
    assert_eq!(f.old_runs(), 1, "the previous build started once");
}

#[test]
fn not_armed_just_runs_the_window() {
    let f = Fixture::new();
    let done = f.launch();
    assert!(!done.swapped && !done.rolled_back);
    assert_eq!(done.code, 0);
    assert_eq!(f.old_runs(), 1);
}
