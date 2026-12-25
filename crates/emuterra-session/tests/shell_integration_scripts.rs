//! The **shell-integration scripts** — as tests.
//!
//! Every test runs under a **temporary `HOME`**: no test of this file reads
//! or writes the developer's own `~/.bashrc`, and no test connects to a
//! host. The names in the fixtures are examples (`web-1`, `db-1`).
//!
//! ## The bash tests are Unix-only, and this is why
//!
//! `bash.sh`, `bash-init.sh` and `bash-login.sh` are **POSIX shell scripts**
//! that a POSIX `bash` reads from a file path. On Windows `bash` is the **WSL
//! launcher**: it is a real bash, in another operating system with another
//! filesystem, and a Windows path handed to it is not the file the test
//! wrote (`C:\Users\…` arrives as `C:Users…`). The three bash tests are
//! therefore `#[cfg(unix)]` — the *scripts* are not what Windows runs, so a
//! Windows pass would be a claim about a shell the platform does not have.
//! The Windows coverage of the same feature is the **platform half**: the
//! scripts are still written, atomically and with the platform's own mode
//! (`the_scripts_are_written_into_the_directory`,
//! `the_scripts_are_written_readable`), the product's resolution of the
//! platform's shell and its **refusal to inject** into a shell it has no
//! script for is `crates/emuterra-ui/tests/default_shell.rs`, and the shell
//! a Windows tab actually runs is
//! `crates/emuterra-ui/tests/windows_shell.rs`.
//!
//! ## The Windows shells have a script of their own
//!
//! `powershell.ps1` is the script of **PowerShell 5.1** and of **PowerShell
//! 7** — one script for the two, because the hooks it uses (the `prompt`
//! function and `PSReadLine`'s `Enter` handler) are the same in both. The
//! script is **read** by the shell, not written into a profile of the
//! person: the plan starts the shell with `-Command ". <file>"`, so the
//! person's own profile is read first and their own prompt is wrapped, not
//! replaced.
//!
//! `cmd.exe` has **no script**: it has no prompt to hook, only the `PROMPT`
//! variable, so the plan sets that variable instead (see
//! `cmd_prompt_with_marks`). The **runtime** proof — a real `powershell.exe`
//! and a real `cmd.exe` under a real ConPTY, with the marks read off the
//! grid — is in `crates/emuterra-ui/tests/default_shell.rs`.

use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use emuterra_session::shell_integration::{self, Shell};

/// The bytes of the four `OSC 133` marks.
const MARK_A: &[u8] = b"\x1b]133;A\x07";
const MARK_B: &[u8] = b"\x1b]133;B\x07";
const MARK_C: &[u8] = b"\x1b]133;C\x07";
const MARK_D0: &[u8] = b"\x1b]133;D;0\x07";
#[cfg(unix)]
const MARK_D1: &[u8] = b"\x1b]133;D;1\x07";

/// Where a mark is in the captured bytes, or `None` when it is not there.
#[cfg(unix)]
fn at(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The number of times a mark is in the captured bytes.
fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

/// The scripts, written into a fresh temporary directory.
fn scripts_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temporary directory");
    shell_integration::write_scripts(&dir.path().join("shell_integration"))
        .expect("the scripts are written");
    dir
}

#[cfg(windows)]
#[test]
fn long_unicode_config_root_saves_settings_and_shell_scripts_owner_only() {
    use std::os::windows::ffi::OsStrExt as _;

    let temp = tempfile::tempdir().expect("a temporary directory");
    let mut root = temp.path().to_path_buf();
    for index in 0..4 {
        root.push(format!(
            "Segment {index} čćž š Српски Ђжћч 😀🚀 {}",
            "x".repeat(52)
        ));
    }
    std::fs::create_dir_all(&root).expect("the long Unicode config root is created");
    let settings_path = root.join("settings.toml");
    assert!(
        settings_path.as_os_str().encode_wide().count() > 300,
        "the test path must exercise long-path handling"
    );

    emuterra_session::Settings::update(&settings_path, "ui.sidebar_width", "333")
        .expect("settings save beyond MAX_PATH");
    let settings = emuterra_session::Settings::load(&settings_path)
        .expect("the long-path settings file loads");
    assert_eq!(settings.int_or_default("ui.sidebar_width"), 333);
    emuterra_fsutil::check_owner_only(&settings_path)
        .expect("the settings file has the owner-only DACL");

    let scripts = root.join("shell_integration");
    shell_integration::write_scripts(&scripts)
        .expect("shell integration scripts write beyond MAX_PATH");
    emuterra_fsutil::check_owner_only(&scripts.join("bash.sh"))
        .expect("the shell integration script has the owner-only DACL");
}

/// A temporary `HOME` holding a `~/.bashrc` with the given text.
#[cfg(unix)]
fn home_with_bashrc(text: &str) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("a temporary HOME");
    std::fs::write(home.path().join(".bashrc"), text).expect("the fixture is written");
    home
}

/// Runs `bash --rcfile <scripts>/bash-init.sh -i` with the given input, and
/// returns **stdout and stderr together**.
///
/// The two streams are one file, because the marks are split between them:
/// bash writes the interactive **prompt** (and the `B` mark that rides on
/// it) to **stderr**, while the marks the script prints go to **stdout**.
/// The file is opened once and written through two descriptors that share
/// one offset, so the bytes keep the order they were written in — which is
/// the order the terminal would see them in.
#[cfg(unix)]
fn run_bash(home: &Path, scripts: &Path, input: &[u8], term: &str) -> Vec<u8> {
    let mut file = tempfile::tempfile().expect("a temporary file");
    let errors = file.try_clone().expect("a second descriptor");
    let mut child = Command::new("bash")
        .arg("--rcfile")
        .arg(scripts.join("bash-init.sh"))
        .arg("-i")
        .env("HOME", home)
        .env("TERM", term)
        .env_remove("BASH_ENV")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(file.try_clone().expect("a third descriptor")))
        .stderr(Stdio::from(errors))
        .spawn()
        .expect("bash is started");
    child
        .stdin
        .as_mut()
        .expect("the input is piped")
        .write_all(input)
        .expect("the input is written");
    drop(child.stdin.take());
    // The status is **not** asserted: `exit` without an argument exits with
    // the status of the last command, and the last command of the input is
    // `false`.
    let _ = child.wait().expect("bash ends");
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0))
        .expect("the file is read back");
    file.read_to_end(&mut bytes).expect("the file is read");
    bytes
}

/// The shell named by `name` is on `PATH`, or the reason it is not.
fn shell_on_path(name: &str) -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "{} is not on PATH, so the {} variant of the script is not checked here",
        name, name
    ))
}

#[cfg(unix)]
#[test]
fn bash_emits_a_b_c_d_in_order_with_the_exit_code() {
    let scripts = scripts_dir();
    let home = home_with_bashrc("export FIXTURE_MARKER=hello\nPS1='FIXTURE> '\n");
    let bytes = run_bash(
        home.path(),
        &scripts.path().join("shell_integration"),
        b"true\nfalse\nexit\n",
        "xterm",
    );

    let a = at(&bytes, MARK_A).expect("the A mark");
    let b = at(&bytes, MARK_B).expect("the B mark");
    let c = at(&bytes, MARK_C).expect("the C mark");
    let d0 = at(&bytes, MARK_D0).expect("the D mark of the command that succeeded");
    let d1 = at(&bytes, MARK_D1).expect("the D mark of the command that failed");
    assert!(
        a < b && b < c && c < d0,
        "the marks are not in order: A at {a}, B at {b}, C at {c}, D;0 at {d0}"
    );
    assert!(
        d0 < d1,
        "the exit codes are not in order: D;0 at {d0}, D;1 at {d1}"
    );
    // The `D` mark carries the exit code of **its** command: `true` is 0
    // and `false` is 1.
    assert_eq!(count(&bytes, MARK_D0), 1, "one command exited with 0");
    assert_eq!(count(&bytes, MARK_D1), 1, "one command exited with 1");
}

#[cfg(unix)]
#[test]
fn bash_init_sources_the_users_bashrc_first() {
    let scripts = scripts_dir();
    let home = home_with_bashrc("export FIXTURE_MARKER=hello\nPS1='FIXTURE-MARKER> '\n");
    let bytes = run_bash(
        home.path(),
        &scripts.path().join("shell_integration"),
        b"exit\n",
        "xterm",
    );
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("FIXTURE-MARKER"),
        "the prompt of the person's own .bashrc is not on the screen: {text}"
    );
}

#[cfg(unix)]
#[test]
fn sourcing_twice_emits_once() {
    let scripts = scripts_dir();
    let integration = scripts.path().join("shell_integration");

    // The same session, twice: the integration is read from the person's
    // `~/.bashrc` **and** from the init file bash was started with.
    let once = home_with_bashrc(&format!(
        "PS1='ONCE> '\n. {}/bash.sh\n",
        integration.display()
    ));
    let twice = home_with_bashrc(&format!(
        "PS1='TWICE> '\n. {}/bash.sh\n",
        integration.display()
    ));
    let single = home_with_bashrc("PS1='SINGLE> '\n");

    let bytes_once = run_bash(once.path(), &integration, b"true\nexit\n", "xterm");
    let bytes_twice = run_bash(twice.path(), &integration, b"true\nexit\n", "xterm");
    let bytes_single = run_bash(single.path(), &integration, b"true\nexit\n", "xterm");

    assert_eq!(
        count(&bytes_twice, MARK_A),
        count(&bytes_single, MARK_A),
        "sourcing the integration twice emits the A mark twice as often"
    );
    assert_eq!(
        count(&bytes_twice, MARK_C),
        count(&bytes_single, MARK_C),
        "sourcing the integration twice emits the C mark twice as often"
    );
    assert!(
        count(&bytes_once, MARK_A) > 0,
        "the single run emitted no A mark at all"
    );
}

#[cfg(unix)]
#[test]
fn a_dumb_terminal_gets_nothing() {
    let scripts = scripts_dir();
    let home = home_with_bashrc("PS1='FIXTURE> '\n");
    let bytes = run_bash(
        home.path(),
        &scripts.path().join("shell_integration"),
        b"true\nexit\n",
        "dumb",
    );
    for mark in [MARK_A, MARK_B, MARK_C, MARK_D0] {
        assert_eq!(
            count(&bytes, mark),
            0,
            "a dumb terminal got a mark: {:?}",
            String::from_utf8_lossy(mark)
        );
    }
}

#[test]
fn zsh_emits_the_four_marks() {
    let zsh = match shell_on_path("zsh") {
        Ok(path) => path,
        Err(reason) => {
            println!("skipped: {reason}");
            return;
        }
    };
    let scripts = scripts_dir();
    let home = tempfile::tempdir().expect("a temporary HOME");
    std::fs::write(
        home.path().join(".zshrc"),
        format!(
            "PS1='FIXTURE> '\n. {}/zsh.sh\n",
            scripts.path().join("shell_integration").display()
        ),
    )
    .expect("the fixture is written");
    let mut file = tempfile::tempfile().expect("a temporary file");
    let errors = file.try_clone().expect("a second descriptor");
    let mut child = Command::new(&zsh)
        .arg("-i")
        .env("HOME", home.path())
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(file.try_clone().expect("a third descriptor")))
        .stderr(Stdio::from(errors))
        .spawn()
        .expect("zsh is started");
    child
        .stdin
        .as_mut()
        .expect("the input is piped")
        .write_all(b"true\nexit\n")
        .expect("the input is written");
    drop(child.stdin.take());
    let _ = child.wait().expect("zsh ends");
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0))
        .expect("the file is read back");
    file.read_to_end(&mut bytes).expect("the file is read");
    for mark in [MARK_A, MARK_B, MARK_C, MARK_D0] {
        assert!(
            count(&bytes, mark) > 0,
            "zsh emitted no {:?} mark",
            String::from_utf8_lossy(mark)
        );
    }
}

#[test]
fn fish_emits_the_four_marks() {
    let fish = match shell_on_path("fish") {
        Ok(path) => path,
        Err(reason) => {
            println!("skipped: {reason}");
            return;
        }
    };
    let scripts = scripts_dir();
    let home = tempfile::tempdir().expect("a temporary HOME");
    let config = home.path().join(".config").join("fish");
    std::fs::create_dir_all(&config).expect("the fixture directory is made");
    std::fs::write(
        config.join("config.fish"),
        format!(
            "set -g fish_prompt 'FIXTURE> '\n. {}/fish.sh\n",
            scripts.path().join("shell_integration").display()
        ),
    )
    .expect("the fixture is written");
    let mut file = tempfile::tempfile().expect("a temporary file");
    let errors = file.try_clone().expect("a second descriptor");
    let mut child = Command::new(&fish)
        .arg("-i")
        .env("HOME", home.path())
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(file.try_clone().expect("a third descriptor")))
        .stderr(Stdio::from(errors))
        .spawn()
        .expect("fish is started");
    child
        .stdin
        .as_mut()
        .expect("the input is piped")
        .write_all(b"true\nexit\n")
        .expect("the input is written");
    drop(child.stdin.take());
    let _ = child.wait().expect("fish ends");
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0))
        .expect("the file is read back");
    file.read_to_end(&mut bytes).expect("the file is read");
    for mark in [MARK_A, MARK_B, MARK_C, MARK_D0] {
        assert!(
            count(&bytes, mark) > 0,
            "fish emitted no {:?} mark",
            String::from_utf8_lossy(mark)
        );
    }
}

#[test]
fn the_scripts_are_written_into_the_directory() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let target = dir.path().join("shell_integration");
    shell_integration::write_scripts(&target).expect("the scripts are written");

    assert_eq!(
        std::fs::read(target.join("bash.sh")).expect("bash.sh is read"),
        Shell::Bash.script().as_bytes()
    );
    assert_eq!(
        std::fs::read(target.join("zsh.sh")).expect("zsh.sh is read"),
        Shell::Zsh.script().as_bytes()
    );
    assert_eq!(
        std::fs::read(target.join("fish.sh")).expect("fish.sh is read"),
        Shell::Fish.script().as_bytes()
    );
    assert_eq!(
        std::fs::read(target.join("bash-init.sh")).expect("bash-init.sh is read"),
        shell_integration::BASH_INIT_SCRIPT.as_bytes()
    );
    assert_eq!(
        std::fs::read(target.join("powershell.ps1")).expect("powershell.ps1 is read"),
        shell_integration::POWERSHELL_SCRIPT.as_bytes()
    );
}

/// The PowerShell script **names the four marks**.
///
/// The script is a file of **text**, and the marks are text in it: this is
/// the claim that the file the plan hands to the shell is the file that
/// emits the marks. The **runtime** proof — a real PowerShell under a real
/// ConPTY — is in `crates/emuterra-ui/tests/default_shell.rs`.
#[test]
fn the_powershell_script_names_the_four_marks() {
    let script = shell_integration::POWERSHELL_SCRIPT;
    for mark in ["133;A", "133;B", "133;C", "133;D"] {
        assert!(
            script.contains(mark),
            "the PowerShell script does not emit the mark {mark}"
        );
    }
    // The working directory is the `OSC 7` sequence, and the script sends
    // it with every prompt.
    assert!(
        script.contains("]7;file://"),
        "the PowerShell script does not send the working directory"
    );
}

#[test]
fn the_scripts_are_written_readable() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let target = dir.path().join("shell_integration");
    shell_integration::write_scripts(&target).expect("the scripts are written");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(target.join("bash.sh"))
            .expect("bash.sh is there")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o644, "the script is not 0644");
    }
}

#[test]
fn the_directory_is_beside_the_settings_file() {
    crate::test_profile::ensure_private_profile();
    let paths = emuterra_session::Paths::resolve();
    assert_eq!(
        paths.shell_integration_dir(),
        paths
            .settings_file()
            .parent()
            .expect("the settings file has a directory")
            .join("shell_integration"),
        "the scripts are not written beside the settings file"
    );
}
