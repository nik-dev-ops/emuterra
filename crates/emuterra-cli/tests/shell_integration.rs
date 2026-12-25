//! `emt shell-integration` — the installer's own claims, as tests.
//!
//! Every test runs in a **temporary home** and against a **temporary**
//! settings file: the installer edits the rc file of the person who runs it,
//! and a test that did that would be a test that changes the world.
//!
//! The claims:
//!
//! | test | the claim |
//! |---|---|
//! | `install_without_yes_writes_nothing` | the diff is printed and **nothing** is written |
//! | `install_with_yes_appends_one_block` | the block is there, once |
//! | `a_second_install_changes_nothing` | the second install is a no-op |
//! | `the_backup_is_written_before_the_rc_file_and_never_overwritten` | the backup is the **old** file and an older backup is never replaced |
//! | `uninstall_removes_exactly_the_block` | the file is the original, byte for byte |
//! | `a_symlinked_rc_file_is_edited_at_its_target` | the link is followed |
//! | `a_symlink_out_of_the_home_is_refused` | the second refusal |
//! | `a_file_that_is_not_a_regular_file_is_refused` | the first refusal |
//! | `the_mode_is_kept` | the rc file keeps its mode |
//! | `print_shows_the_snippet_for_a_remote_host` | the snippet is printed, and the host is not written to |
//! | `status_json_names_each_shell` | the JSON names every shell |

use std::fs;
use std::path::{Path, PathBuf};

use emuterra_cli::cmd_shell_integration as si;
use emuterra_cli::Ctx;
use emuterra_session::shell_integration::{self, Shell};
use tempfile::TempDir;

/// A temporary home with a settings file beside it.
struct Fixture {
    /// The temporary directory: the home, and the place the settings live.
    dir: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        fs::write(dir.path().join("settings.toml"), "").expect("the settings file");
        Fixture { dir }
    }

    /// The home: the directory itself.
    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// The context: the settings file is the one in the temporary directory.
    fn ctx(&self) -> Ctx {
        Ctx {
            settings_path: Some(self.dir.path().join("settings.toml")),
            ..Ctx::default()
        }
    }

    /// The context with `--yes`.
    fn ctx_yes(&self) -> Ctx {
        Ctx {
            yes: true,
            ..self.ctx()
        }
    }

    /// The rc file of a shell.
    fn rc(&self, shell: Shell) -> PathBuf {
        shell_integration::rc_file(shell, self.home())
    }
}

/// The text of a file, or the empty string when it is not there.
fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn install_without_yes_writes_nothing() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    let out = si::install(&f.ctx(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "the command did what it was asked: {out:?}");
    assert!(
        out.stdout.contains("emuterra shell integration"),
        "the diff is printed: {}",
        out.stdout
    );
    assert!(
        out.stderr.contains("nothing was written"),
        "the command says that it wrote nothing: {}",
        out.stderr
    );
    assert_eq!(
        read(&rc),
        "export EDITOR=vi\n",
        "the rc file is byte for byte what it was"
    );
}

#[test]
fn install_with_yes_appends_one_block() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let text = read(&rc);
    assert!(
        text.starts_with("export EDITOR=vi\n"),
        "the person's own lines come first: {text}"
    );
    assert_eq!(
        text.matches(shell_integration::BLOCK_BEGIN).count(),
        1,
        "there is exactly one block: {text}"
    );
    assert!(
        text.contains(shell_integration::BLOCK_END),
        "the block is closed: {text}"
    );
    assert!(
        text.contains("bash.sh"),
        "the block sources the script: {text}"
    );
}

#[test]
fn a_second_install_changes_nothing() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let after_the_first = read(&rc);
    let backups_after_the_first = backups(&rc);

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        read(&rc),
        after_the_first,
        "the second install changed nothing"
    );
    assert_eq!(
        backups(&rc),
        backups_after_the_first,
        "and it wrote no second backup"
    );
    assert!(
        out.stdout.contains("already installed"),
        "and it says so: {}",
        out.stdout
    );
}

#[test]
fn the_backup_is_written_before_the_rc_file_and_never_overwritten() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let first = backups(&rc);
    assert_eq!(first.len(), 1, "there is one backup: {first:?}");
    assert_eq!(
        read(&first[0]),
        "export EDITOR=vi\n",
        "the backup holds the file as it was **before** the write"
    );

    // The person takes the block away by hand and installs again: the second
    // install writes a second backup, and the first one is **not** replaced.
    let text = read(&rc);
    let without = shell_integration::plan_uninstall(&text).expect("the block is there");
    fs::write(&rc, without).expect("the rc file");

    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let second = backups(&rc);

    assert_eq!(second.len(), 2, "there are two backups: {second:?}");
    assert_eq!(
        read(&second[0]),
        "export EDITOR=vi\n",
        "the first backup is unchanged"
    );
    assert_ne!(
        second[0], second[1],
        "the two backups have different names: {second:?}"
    );
    assert!(
        second[1]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains(shell_integration::BACKUP_SUFFIX),
        "the backup's name carries the suffix: {:?}",
        second[1]
    );
}

#[test]
fn a_backup_name_that_is_taken_is_not_overwritten() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let first = backups(&rc);

    // The **same** name, written by hand, with a marker in it: the installer
    // must not replace it.
    let taken = f.home().join(".bashrc.emuterra.bak-19990101-000000");
    fs::write(&taken, "MARKER\n").expect("the taken name");

    let text = read(&rc);
    let without = shell_integration::plan_uninstall(&text).expect("the block is there");
    fs::write(&rc, without).expect("the rc file");
    si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(
        read(&taken),
        "MARKER\n",
        "the backup that was already there is not overwritten"
    );
    assert!(
        backups(&rc).len() >= 2,
        "and the new backup has a name of its own: {:?}",
        backups(&rc)
    );
    assert!(
        backups(&rc).iter().any(|p| p != &first[0]),
        "the new backup is not the first one"
    );
}

#[test]
fn uninstall_removes_exactly_the_block() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    let original = "export EDITOR=vi\nexport PAGER=less\n";
    fs::write(&rc, original).expect("the rc file");

    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    assert_ne!(read(&rc), original, "the install changed the file");

    let out = si::uninstall(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(
        read(&rc),
        original,
        "the file is the original, byte for byte"
    );
}

#[test]
fn uninstall_without_yes_writes_nothing() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let installed = read(&rc);

    let out = si::uninstall(&f.ctx(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        out.stderr.contains("nothing was written"),
        "the command says that it wrote nothing: {}",
        out.stderr
    );
    assert_eq!(read(&rc), installed, "the rc file is unchanged");
}

#[test]
fn a_symlinked_rc_file_is_edited_at_its_target() {
    let f = Fixture::new();
    let real = f.home().join("my-bashrc");
    fs::write(&real, "export EDITOR=vi\n").expect("the target");
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&real, &link) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        read(&real).contains(shell_integration::BLOCK_BEGIN),
        "the target carries the block: {}",
        read(&real)
    );
    assert!(
        fs::symlink_metadata(&link)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        "the link is still a link"
    );
    assert!(
        out.stdout.contains(&real.display().to_string()),
        "the diff says which file is edited: {}",
        out.stdout
    );
}

#[test]
fn a_symlink_out_of_the_home_is_refused() {
    let f = Fixture::new();
    let outside = TempDir::new().expect("a temporary directory");
    let target = outside.path().join("profile");
    fs::write(&target, "export EDITOR=vi\n").expect("the target");
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&target, &link) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 8, "the refusal is a configuration fault: {out:?}");
    assert!(
        out.stderr.contains("outside"),
        "the refusal says why: {}",
        out.stderr
    );
    assert_eq!(
        read(&target),
        "export EDITOR=vi\n",
        "the file outside the home is byte for byte what it was"
    );
}

#[test]
fn a_file_that_is_not_a_regular_file_is_refused() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::create_dir_all(&rc).expect("the directory");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 8, "the refusal is a configuration fault: {out:?}");
    assert!(
        out.stderr.contains("not a regular file"),
        "the refusal says why: {}",
        out.stderr
    );
    assert!(
        rc.is_dir(),
        "the directory is still a directory: the atomic write would have replaced it"
    );
}

/// A **symlinked parent directory** is a way out of the home that the file's
/// own path does not show — and the installer **creates** the missing
/// directories, so the file lands outside the home.
#[test]
fn a_symlinked_parent_directory_out_of_the_home_is_refused() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fixture::new();
    let outside = TempDir::new().expect("a temporary directory");
    let config = f.home().join(".config");
    if let Err(reason) = symlink_dir(outside.path(), &config) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Fish, f.home());

    assert_eq!(out.code, 8, "the refusal is a configuration fault: {out:?}");
    assert!(
        out.stderr.contains("outside"),
        "the refusal says why: {}",
        out.stderr
    );
    assert!(
        !outside.path().join("fish").exists(),
        "nothing was created outside the home: {:?}",
        outside.path()
    );
}

/// A fifo **behind** a symlink is a fifo as far as the write is concerned —
/// and reading it blocks for ever, so the refusal has to come **before** the
/// read.
#[test]
fn a_fifo_behind_a_symlink_is_refused_and_does_not_hang() {
    let f = Fixture::new();
    let fifo = f.home().join("fifo");
    if let Err(reason) = make_fifo(&fifo) {
        println!("skipped: {reason}");
        return;
    }
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&fifo, &link) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 8, "the refusal is a configuration fault: {out:?}");
    assert!(
        out.stderr.contains("not a regular file"),
        "the refusal says why: {}",
        out.stderr
    );
    assert!(
        is_fifo(&fifo),
        "the fifo is still a fifo: nothing was written through it"
    );
}

/// `status` reads the file through the **same** function the installer does,
/// so a fifo is a sentence there too and the two commands agree.
#[test]
fn status_says_that_a_file_it_cannot_read_is_a_problem() {
    let f = Fixture::new();
    let fifo = f.home().join("fifo");
    if let Err(reason) = make_fifo(&fifo) {
        println!("skipped: {reason}");
        return;
    }
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&fifo, &link) {
        println!("skipped: {reason}");
        return;
    }

    let rows = si::statuses(&f.ctx(), f.home()).expect("the status");

    let bash = rows.iter().find(|r| r.shell == "bash").expect("bash");
    assert!(
        bash.problem.is_some(),
        "the row says that the file could not be read: {bash:?}"
    );
    assert!(!bash.installed, "and it does not claim a block: {bash:?}");
}

/// The block sources a script — and the script has to be **there**, or the
/// block is inert and the integration is silently absent.
#[test]
fn the_install_writes_the_script_the_block_points_at() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let script = f.home().join("shell_integration").join("bash.sh");
    assert!(
        script.exists(),
        "the script the block points at is there: {}",
        script.display()
    );
    let text = read(&rc);
    // The block puts the path in a **double-quoted shell word**, and that
    // word escapes a backslash, a `"`, a `$` and a backtick with another
    // backslash. A Windows path is made of backslashes, so comparing the
    // block's text against `script.display()` would fail for a block that is
    // correct — and for a block that is not, too. The word is read back out
    // through the same quoting rule instead: what the block names has to be
    // the file that was written.
    assert_eq!(
        quoted_path(&text),
        script.display().to_string(),
        "the block points at the script that was written: {text}"
    );
}

/// The path a **double-quoted shell word** in the block names.
///
/// The installer's own rule (`quote_for_shell`) puts a backslash before `\`,
/// `"`, `$` and a backtick, so reading the word back is the reverse of that
/// and nothing else.
fn quoted_path(block: &str) -> String {
    const OPENS: &str = "if [ -f \"";
    let start = block
        .find(OPENS)
        .unwrap_or_else(|| panic!("the block tests the file: {block}"))
        + OPENS.len();
    let mut out = String::new();
    let mut chars = block[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return out,
            '\\' => out.push(chars.next().unwrap_or('\\')),
            other => out.push(other),
        }
    }
    panic!("the block's path is not closed: {block}");
}

/// Without `--yes` **nothing** is written — not the block and not the script.
#[test]
fn install_without_yes_writes_neither_the_block_nor_the_script() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    let out = si::install(&f.ctx(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        !f.home().join("shell_integration").exists(),
        "the script directory was not created"
    );
    assert!(
        out.stderr.contains("the script would be written to"),
        "the note says where the script would go: {}",
        out.stderr
    );
}

/// A block whose **script was deleted** is an inert block: the command says
/// so, and it writes the script again.
#[test]
fn a_missing_script_is_written_again() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let script = f.home().join("shell_integration").join("bash.sh");
    fs::remove_file(&script).expect("the script is removed");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        script.exists(),
        "the script is there again: {}",
        script.display()
    );
    assert!(
        out.stderr.contains("the script was missing"),
        "and the command says so: {}",
        out.stderr
    );
}

/// A **chain** of symlinks is a link to the file at the end of it, and the
/// atomic write publishes with a `rename` — so a chain followed for one hop
/// only had its **inner** link replaced by a regular file, and the file at
/// the end never got the block.
#[test]
fn a_chain_of_symlinks_is_followed_to_the_end() {
    let f = Fixture::new();
    let real = f.home().join("real");
    fs::write(&real, "export EDITOR=vi\n").expect("the file at the end");
    let link2 = f.home().join("link2");
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&real, &link2) {
        println!("skipped: {reason}");
        return;
    }
    if let Err(reason) = symlink(&link2, &link) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        read(&real).contains(shell_integration::BLOCK_BEGIN),
        "the file at the end of the chain carries the block: {}",
        read(&real)
    );
    assert!(
        fs::symlink_metadata(&link2)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        "the inner link is still a link"
    );
    assert!(
        fs::symlink_metadata(&link)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        "the outer link is still a link"
    );
}

/// The refusal names the **resolved** target: the sentence must send the
/// person to the file they have to look at, and not to an intermediate link
/// that is inside the home.
#[test]
fn the_refusal_names_the_resolved_target() {
    let f = Fixture::new();
    let outside = TempDir::new().expect("a temporary directory");
    let target = outside.path().join("real");
    fs::write(&target, "export EDITOR=vi\n").expect("the file outside");
    let link2 = f.home().join("link2");
    let link = f.rc(Shell::Bash);
    if let Err(reason) = symlink(&target, &link2) {
        println!("skipped: {reason}");
        return;
    }
    if let Err(reason) = symlink(&link2, &link) {
        println!("skipped: {reason}");
        return;
    }

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 8, "the refusal is a configuration fault: {out:?}");
    assert!(
        out.stderr.contains(&target.display().to_string()),
        "the refusal names the file the chain ends at: {}",
        out.stderr
    );
    assert!(
        !out.stderr.contains(&link2.display().to_string()),
        "and not the intermediate link, which is inside the home: {}",
        out.stderr
    );
    assert_eq!(
        read(&target),
        "export EDITOR=vi\n",
        "the file outside the home is byte for byte what it was"
    );
}

/// The block **twice** is a file the tool can get out of: the uninstall
/// removes **every** block, not only the first one.
#[test]
fn every_block_is_removed() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    let block = shell_integration::install_block(
        Shell::Bash,
        &f.home().join("shell_integration").join("bash.sh"),
    );
    fs::write(&rc, format!("export A=1\n{block}export B=2\n{block}")).expect("the rc file");

    let out = si::uninstall(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let text = read(&rc);
    assert!(
        !text.contains(shell_integration::BLOCK_BEGIN),
        "no block is left: {text}"
    );
    assert_eq!(
        text, "export A=1\nexport B=2\n",
        "and the person's own lines are all that is left"
    );
}

/// A file with a **begin marker and no end marker** is a file the person
/// cannot get out of with the tool — the only way out must not be a manual
/// edit.
#[test]
fn a_broken_block_is_repaired() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(
        &rc,
        format!(
            "export EDITOR=vi\n{}\nif [ -f \"/x\" ]; then . \"/x\"; fi\n",
            shell_integration::BLOCK_BEGIN
        ),
    )
    .expect("the rc file");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let text = read(&rc);
    assert_eq!(
        text.matches(shell_integration::BLOCK_BEGIN).count(),
        1,
        "there is exactly one block: {text}"
    );
    assert!(
        text.contains(shell_integration::BLOCK_END),
        "and it is closed: {text}"
    );
    assert!(
        text.starts_with("export EDITOR=vi\n"),
        "the person's own line is still there: {text}"
    );
}

/// The lock the tests that change the **environment** take.
///
/// The environment is **process-wide**, and the tests of one binary run in
/// parallel threads: a test that sets `XDG_CONFIG_HOME` and a test that
/// installs **fish** would otherwise see each other's world.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Sets an environment variable for the time of a test — and puts it back.
struct EnvVar {
    name: &'static str,
    was: Option<std::ffi::OsString>,
}

impl EnvVar {
    fn set(name: &'static str, value: &Path) -> Self {
        let was = std::env::var_os(name);
        std::env::set_var(name, value);
        EnvVar { name, was }
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        match &self.was {
            Some(value) => std::env::set_var(self.name, value),
            None => std::env::remove_var(self.name),
        }
    }
}

/// fish reads `$XDG_CONFIG_HOME/fish/config.fish` when that variable is set
/// and `~/.config/fish/config.fish` only when it is not — so the installer
/// has to write the file the shell reads.
#[test]
fn fish_is_installed_in_the_xdg_directory() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fixture::new();
    let xdg = TempDir::new().expect("a temporary directory");
    let _xdg_var = EnvVar::set("XDG_CONFIG_HOME", xdg.path());

    let out = si::install(&f.ctx_yes(), Shell::Fish, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let rc = xdg.path().join("fish").join("config.fish");
    assert!(
        rc.exists(),
        "the file fish reads is the one that was written: {}",
        rc.display()
    );
    assert!(
        !f.home().join(".config").join("fish").exists(),
        "and not the file fish does not read"
    );
}

/// A **login** bash reads `~/.bash_profile` (or `~/.bash_login`, or
/// `~/.profile`) and not `~/.bashrc` — and the installer edits `~/.bashrc`,
/// so the person is told.
#[test]
fn the_install_says_that_a_login_bash_reads_the_profile() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        out.stderr.contains(".bash_profile"),
        "the note names the profile files: {}",
        out.stderr
    );
}

/// The `--json` flag is a contract for scripts: the three commands that can
/// be asked for it answer with it.
#[test]
fn install_json_is_json() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    let ctx = Ctx {
        json: true,
        yes: true,
        ..f.ctx()
    };

    let out = si::install(&ctx, Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the JSON parses");
    assert_eq!(value["shell"], "bash", "the shell is named: {value}");
    assert_eq!(value["written"], true, "the write is answered: {value}");
    assert!(
        value["diff"]
            .as_str()
            .unwrap_or_default()
            .contains("emuterra shell integration"),
        "the diff is in the JSON: {value}"
    );
    assert!(value["script"].is_string(), "the script is named: {value}");
}

#[test]
fn install_json_answers_that_nothing_was_written() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    let ctx = Ctx {
        json: true,
        ..f.ctx()
    };

    let out = si::install(&ctx, Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the JSON parses");
    assert_eq!(value["written"], false, "nothing was written: {value}");
    assert_eq!(
        read(&rc),
        "export EDITOR=vi\n",
        "and the rc file is byte for byte what it was"
    );
}

#[test]
fn uninstall_json_is_json() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    si::install(&f.ctx_yes(), Shell::Bash, f.home());
    let ctx = Ctx {
        json: true,
        yes: true,
        ..f.ctx()
    };

    let out = si::uninstall(&ctx, Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the JSON parses");
    assert_eq!(value["shell"], "bash", "the shell is named: {value}");
    assert_eq!(value["written"], true, "the write is answered: {value}");
    assert_eq!(
        read(&rc),
        "export EDITOR=vi\n",
        "and the file is the original, byte for byte"
    );
}

#[test]
fn print_json_is_json() {
    let ctx = Ctx {
        json: true,
        ..Ctx::default()
    };

    let out = si::print_snippet_with(&ctx, Shell::Bash);

    assert_eq!(out.code, 0, "{out:?}");
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the JSON parses");
    assert_eq!(value["shell"], "bash", "the shell is named: {value}");
    assert_eq!(
        value["remote"], true,
        "the snippet is for a remote host: {value}"
    );
    assert!(
        value["snippet"]
            .as_str()
            .unwrap_or_default()
            .contains("emuterra shell integration"),
        "the snippet is in the JSON: {value}"
    );
}

/// The mode is a **Unix** thing: on Windows the read-only flag is the only
/// mode there is, and there is nothing to keep.
#[cfg(unix)]
#[test]
fn the_mode_is_kept() {
    let f = Fixture::new();
    let rc = f.rc(Shell::Bash);
    fs::write(&rc, "export EDITOR=vi\n").expect("the rc file");
    set_mode(&rc, 0o600);

    let out = si::install(&f.ctx_yes(), Shell::Bash, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    assert_eq!(mode_of(&rc), 0o600, "the rc file keeps the mode it had");
}

#[test]
fn print_shows_the_snippet_for_a_remote_host() {
    let out = si::print_snippet(Shell::Bash);

    assert_eq!(out.code, 0, "{out:?}");
    assert!(
        out.stdout.contains(shell_integration::BLOCK_BEGIN),
        "the snippet is the block: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains(".emuterra-shell-integration"),
        "the snippet names where the script goes on the host: {}",
        out.stdout
    );
    assert!(
        !out.stdout.contains("/.config/emuterra"),
        "the snippet does not name a path of this machine: {}",
        out.stdout
    );
}

#[test]
fn status_json_names_each_shell() {
    let f = Fixture::new();
    let ctx = Ctx {
        json: true,
        ..f.ctx()
    };

    let out = si::status(&ctx, f.home());

    assert_eq!(out.code, 0, "{out:?}");
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the JSON parses");
    let shells = value["shells"].as_array().expect("the shells are listed");
    let names: Vec<&str> = shells
        .iter()
        .map(|s| s["shell"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(names, vec!["bash", "zsh", "fish"], "every shell is named");
    for shell in shells {
        assert!(
            shell["injection"].is_string(),
            "the injection is named: {shell}"
        );
        assert!(
            shell["installed"].is_boolean(),
            "the block is answered: {shell}"
        );
        assert!(
            shell["rc_file"].is_string(),
            "the rc file is named: {shell}"
        );
    }
}

#[test]
fn status_says_that_the_block_is_installed() {
    let f = Fixture::new();
    fs::write(f.rc(Shell::Bash), "export EDITOR=vi\n").expect("the rc file");
    si::install(&f.ctx_yes(), Shell::Bash, f.home());

    let rows = si::statuses(&f.ctx(), f.home()).expect("the status");

    let bash = rows.iter().find(|r| r.shell == "bash").expect("bash");
    assert!(bash.installed, "the block is installed: {bash:?}");
    assert_eq!(bash.backups.len(), 1, "the backup is named: {bash:?}");
    let zsh = rows.iter().find(|r| r.shell == "zsh").expect("zsh");
    assert!(!zsh.installed, "and zsh has none: {zsh:?}");
}

#[test]
fn an_unknown_shell_is_a_usage_fault() {
    let f = Fixture::new();
    let out = si::run(
        &f.ctx(),
        &emuterra_cli::ShellIntegrationAction::Install {
            shell: "powershell".to_string(),
        },
        Some(f.home()),
    );

    assert_eq!(out, 2, "a name this build does not know is a usage fault");
}

/// The backups of an rc file, in the order the directory gives them.
fn backups(rc: &Path) -> Vec<PathBuf> {
    let parent = rc.parent().expect("the rc file has a parent");
    let name = rc.file_name().unwrap().to_string_lossy();
    let prefix = format!("{name}{}", shell_integration::BACKUP_SUFFIX);
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().starts_with(prefix.as_str()))
                .unwrap_or(false)
        })
        .collect();
    out.sort();
    out
}

/// Makes a **fifo** — or says why it could not be made.
///
/// The fifo is the hazard the refusal is about: reading one blocks for ever,
/// so the tool has to refuse it **before** it opens it. On Windows there is
/// no fifo, and the test says so and returns.
#[cfg(unix)]
fn make_fifo(path: &Path) -> Result<(), String> {
    use std::process::Command;
    let status = Command::new("mkfifo")
        .arg(path)
        .status()
        .map_err(|e| format!("mkfifo cannot be run here: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("the fifo cannot be made here".to_string())
    }
}

/// Makes a **fifo** — or says why it could not be made.
#[cfg(not(unix))]
fn make_fifo(_path: &Path) -> Result<(), String> {
    Err("this platform has no fifo".to_string())
}

/// Whether a path is a **fifo**.
#[cfg(unix)]
fn is_fifo(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_fifo())
        .unwrap_or(false)
}

/// Whether a path is a **fifo** — nothing to check on a platform that has
/// none.
#[cfg(not(unix))]
fn is_fifo(_path: &Path) -> bool {
    false
}

/// Makes a symbolic link — or says why it could not be made.
///
/// The **skip** is a printed reason and an early return, the way the rest of
/// this repository does it: a machine that does not allow a symbolic link
/// here is a machine on which the claim cannot be checked, and a test that
/// fails there would be a test that fails for the wrong reason.
#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| format!("the link cannot be made: {e}"))
}

/// Makes a symbolic link — or says why it could not be made.
#[cfg(windows)]
fn symlink(target: &Path, link: &Path) -> Result<(), String> {
    std::os::windows::fs::symlink_file(target, link)
        .map_err(|e| format!("this machine does not allow a symbolic link here: {e}"))
}

/// Makes a symbolic link **to a directory** — or says why it could not be made.
///
/// On Windows a directory link is a different kind of link from a file link
/// (`symlink_dir`); a file link that points at a directory is not traversed, so
/// it would not test the refusal at all.
#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) -> Result<(), String> {
    symlink(target, link)
}

/// Makes a symbolic link to a directory — or says why it could not be made.
#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) -> Result<(), String> {
    std::os::windows::fs::symlink_dir(target, link)
        .map_err(|e| format!("this machine does not allow a symbolic link here: {e}"))
}

/// The mode of a file.
#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).expect("the file").permissions().mode() & 0o7777
}

/// Sets the mode of a file.
#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the mode");
}
