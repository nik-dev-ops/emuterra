//! Home directory: source, order and behaviour **when it is missing**.
//!
//! The defect this file covers was found by running a real Windows machine, not
//! by reading the code: `HOME` **does not exist on Windows** (there it is
//! `USERPROFILE`, and for network profiles `HOMEDRIVE` + `HOMEPATH`), while on
//! Unix it is always present. Therefore the old code
//! (`env::var_os("HOME").unwrap_or_else(|| PathBuf::from("/"))`) could pass the
//! whole M0, two reviews and CI.
//!
//! On Unix the absence of `HOME` **can** be produced deliberately — by a
//! subprocess — so that edge is tested on a real machine here, and not only on
//! Windows.
//!
//! `HOME` is read in this file **as a claim about the contract**, not as a source
//! of a value for production code: the first test requires `home_dir()` to return
//! exactly what `HOME` says, and the subprocess test requires the subprocess to
//! **not have** `HOME`. That is why this file is deliberately excluded from the
//! structural check in `home_source.rs`.

use emuterra_sshconf::ResolveOpts;
#[cfg(not(windows))]
use emuterra_sshconf::TokenCtx;

/// The name of the directory that "does not exist" and serves as the fallback
/// when the home is not known. Its appearance in a path is a message in itself:
/// the diagnostic will say `emuterra-home-unknown`, and not some invented place
/// that looks valid.
#[cfg(not(windows))]
const FALLBACK_NAME: &str = "emuterra-home-unknown";

/// The marker that the subprocess **was** started without `HOME`. Without this
/// marker the test could pass because it "was skipped", and not because it proved
/// something — exactly the class this project already keeps in mind
/// (`real_config.rs` skips with a reason).
#[cfg(not(windows))]
const PROOF: &str = "SUBPROCESS_WITHOUT_HOME_RAN";

#[test]
#[cfg(not(windows))]
fn home_comes_from_the_home_variable() {
    let h = emuterra_sshconf::home_dir().expect("a Unix environment has `HOME`");
    let from_env = std::env::var_os("HOME").expect(
        "the test precondition assumes `HOME` — otherwise we would have nothing to compare with",
    );
    assert_eq!(h, std::path::PathBuf::from(from_env));
    assert!(h.is_absolute(), "home must be absolute: {h:?}");
    assert_ne!(
        h.as_os_str(),
        std::ffi::OsStr::new("/"),
        "`/` was the exact symptom of falling back to the root"
    );
}

#[test]
#[cfg(windows)]
fn home_comes_from_userprofile_and_is_not_the_root() {
    // Windows has no `HOME`; a claim that was earlier false here.
    assert!(
        std::env::var_os("HOME").is_none() || std::env::var_os("USERPROFILE").is_some(),
        "on Windows the home must come from `USERPROFILE`"
    );
    let h = emuterra_sshconf::home_dir().expect("Windows must have `USERPROFILE`");
    assert!(
        h.is_absolute(),
        "the home on Windows must be absolute, not the disk root: {h:?}"
    );
    assert_ne!(
        h.as_os_str(),
        std::ffi::OsStr::new(""),
        "an empty `USERPROFILE` means there is no answer, not that the home is empty"
    );
    assert_ne!(
        h.file_name(),
        Some(std::ffi::OsStr::new("")),
        "a path that ends with a separator is the disk root, not the user directory"
    );
}

/// The extreme case: the default path to the ssh config is **never** relative,
/// empty or a root. This is a claim the Windows test cannot execute (there the
/// test does not run if there is no config), so it is executable here on Unix.
#[test]
fn the_default_path_is_absolute_and_is_not_the_root() {
    let ssh_dir = ResolveOpts::default().ssh_dir;
    assert!(
        ssh_dir.is_absolute(),
        "ssh_dir must be absolute: {ssh_dir:?}"
    );
    assert_ne!(ssh_dir, std::path::PathBuf::from("/.ssh"));
    assert_ne!(ssh_dir, std::path::PathBuf::from(".ssh"));
    assert_ne!(
        ssh_dir.file_name(),
        None,
        "`.ssh` without a directory is a relative path: {ssh_dir:?}"
    );
}

/// A subprocess **without** `HOME` — that is the *real* situation on Windows,
/// reproduced on Unix so we do not wait for a Windows machine.
///
/// It falls back to `FALLBACK_NAME`, not to `/`: `/` is an absolute path that
/// **cannot** be found on Windows without a disk prefix, so it silently becomes
/// relative — `\.ssh\config`, a bug reported as "the
/// file does not exist".
#[cfg(not(windows))]
#[test]
fn a_subprocess_without_home_does_not_fall_back_to_the_root() {
    let output = std::process::Command::new(std::env::current_exe().expect("my own binary"))
        .args([
            "--exact",
            "home::the_subprocess_without_home_asserts",
            "--nocapture",
        ])
        .env_remove("HOME")
        .output()
        .expect("the subprocess without `HOME` starts");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "the subprocess without `HOME` must pass, and it failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(PROOF),
        "the subprocess was not really started without `HOME`, so it did not prove anything either (output: {stdout:?})"
    );
}

/// Only as a subprocess (`--exact`), without `HOME` in the environment.
///
/// If `HOME` is **present** here, the test was started from an ordinary
/// `cargo test` where it proves nothing, so it is skipped with a reason — never
/// silently, and never in a way that looks like it passed (which is why the
/// outside test looks for [`PROOF`] in the output).
#[cfg(not(windows))]
#[test]
fn the_subprocess_without_home_asserts() {
    if std::env::var_os("HOME").is_some() {
        println!("skipped: `HOME` is set; this test only proves anything as a subprocess");
        return;
    }
    let home = TokenCtx::from_env().home;
    assert_ne!(
        home.as_os_str(),
        std::ffi::OsStr::new("/"),
        "without a known home `%d` and `~` must not give the root: {home:?}"
    );
    assert!(
        !home.as_os_str().is_empty(),
        "an empty home is not a directory"
    );

    let ssh_dir = ResolveOpts::default().ssh_dir;
    assert_ne!(ssh_dir, std::path::PathBuf::from("/.ssh"));
    assert!(
        ssh_dir.is_absolute(),
        "without `HOME` the path must not become relative: {ssh_dir:?}"
    );
    assert!(
        ssh_dir.to_string_lossy().contains(FALLBACK_NAME),
        "the fallback must be **recognisable** in the diagnostic, not an arbitrary place: {ssh_dir:?}"
    );
    assert!(
        !ssh_dir.exists(),
        "the fallback directory is never created — otherwise `Include` in it would \
         silently read the wrong file: {ssh_dir:?}"
    );
    println!("{PROOF}: home={home:?} ssh_dir={ssh_dir:?}");
}
