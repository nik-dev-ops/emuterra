//! `emt shell-integration status | print | install | uninstall`.
//!
//! ## What it is
//!
//! The **shell integration** is the four `OSC 133` scripts that tell the program where
//! the prompt was, where the command started and what it returned. The **local** shell
//! is started **with** them.
//!
//! This command is the **other** way, the explicit and reversible one: a person who
//! wants the integration to be there **whatever** starts the shell asks for the rc file
//! to be edited.
//!
//! * **the diff comes first** — nothing is written without `--yes`, and the
//!   diff is printed either way;
//! * **the backup is written before the rc file** — a backup taken after the
//!   write is a copy of the new file;
//! * **one marked block** — a second install changes nothing, and an
//!   uninstall removes exactly what the install added;
//! * **a remote host is never written to** — `print` shows the snippet a
//!   person puts there by hand.
//!
//! ## The exit codes
//!
//! * `0` — the command did what it was asked (and "asked" may mean "showed
//!   the diff and wrote nothing");
//! * `2` — a usage fault: a shell this build does not know;
//! * `8` — the file could not be read or written, or the installer refused it.
//!
//! ## The output is **computed** and then printed
//!
//! Every command here has an `output` that hands back the bytes and the exit
//! code, and a thin `run` that prints them. "Nothing was written without
//! `--yes`" is a claim about **bytes**, and a claim about bytes cannot be
//! checked by a test that cannot see them.

use std::path::{Path, PathBuf};

use emuterra_session::shell_integration::{
    self, file_name, install_block, plan_install, plan_uninstall, rc_file_with, remote_block,
    unified_diff_named, Shell, ShellIntegrationError,
};

use crate::{Ctx, Output, ShellIntegrationAction, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};

/// The settings key that says whether the **local** shell is started with the
/// scripts.
const INJECTION_KEY: &str = "terminal.shell_integration";

/// `emt shell-integration …` — the dispatcher the binary calls.
pub fn run(ctx: &Ctx, action: &ShellIntegrationAction, home: Option<&Path>) -> u8 {
    let Some(home) = home else {
        return Output::fault(
            "✗ the home directory is not known; the shell integration is a file of your own home\n",
            EXIT_CONFIG,
        )
        .print();
    };
    match action {
        ShellIntegrationAction::Status => status(ctx, home).print(),
        ShellIntegrationAction::Print { shell } => match shell_of(shell) {
            Ok(shell) => print_snippet_with(ctx, shell).print(),
            Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_USAGE).print(),
        },
        ShellIntegrationAction::Install { shell } => match shell_of(shell) {
            Ok(shell) => install(ctx, shell, home).print(),
            Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_USAGE).print(),
        },
        ShellIntegrationAction::Uninstall { shell } => match shell_of(shell) {
            Ok(shell) => uninstall(ctx, shell, home).print(),
            Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_USAGE).print(),
        },
    }
}

/// The shell a name stands for — or the sentence that says what there is.
fn shell_of(name: &str) -> Result<Shell, String> {
    Shell::from_name(name).ok_or_else(|| {
        format!(
            "`{name}` is not a shell this build integrates: {}",
            Shell::ALL
                .iter()
                .map(|s| s.name())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

/// The **XDG configuration directory**, when there is one.
///
/// It is the directory the person's own shells read their configuration from,
/// and fish reads its rc file out of it — so the installer has to edit the
/// file the shell opens and not the one it assumes.
///
/// A **relative** path is ignored: the XDG specification says that a
/// relative path must be ignored, and a path that depends on the working
/// directory of the shell is a path the installer cannot reason about.
fn xdg_config_home() -> Option<PathBuf> {
    let value = std::env::var_os("XDG_CONFIG_HOME")?;
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Some(path)
    } else {
        None
    }
}

/// The directories the person's own rc files may live in: the **home**, and
/// the **XDG configuration directory** when there is one.
///
/// They are the roots of the installer's second refusal: a file outside
/// every one of them is not the person's own rc file, and a file inside one
/// of them is.
fn roots_of(home: &Path) -> Vec<PathBuf> {
    let mut out = vec![home.to_path_buf()];
    if let Some(xdg) = xdg_config_home() {
        out.push(xdg);
    }
    out
}

/// The note a shell's install carries — the sentence about the file the
/// shell reads in the case the installer cannot cover.
///
/// A **login** bash reads `~/.bash_profile` (or `~/.bash_login`, or
/// `~/.profile`) and not `~/.bashrc`, and the installer edits `~/.bashrc`.
/// The person is **told**, and the note names the profile files: a person
/// who knows why the integration is missing in a login shell is a person who
/// can fix it, and a person who is not told is a person who wonders.
fn login_note(shell: Shell) -> String {
    match shell_integration::login_note(shell) {
        Some(note) => format!("note: {note}\n"),
        None => String::new(),
    }
}

/// The rc file of a shell — the one the shell **reads**.
fn rc_of(shell: Shell, home: &Path) -> PathBuf {
    rc_file_with(shell, home, xdg_config_home().as_deref())
}

/// The directory the **scripts** live in — beside the settings file.
///
/// The settings file is the anchor, for the same reason the syntax directory
/// is: the scripts are written where the person's settings are, and a command
/// that was given a settings file by hand must use **that** directory.
fn scripts_dir(ctx: &Ctx) -> Result<PathBuf, String> {
    let settings = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to settings.toml"
            .to_string()
    })?;
    Ok(emuterra_session::paths::shell_integration_dir_beside(
        &settings,
    ))
}

/// One row of `emt shell-integration status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellStatus {
    /// The shell's own name.
    pub shell: &'static str,
    /// Whether the **local** shell is started with the scripts: `auto` or
    /// `off`.
    pub injection: String,
    /// Whether the rc file carries the block.
    pub installed: bool,
    /// The rc file that would be edited.
    pub rc_file: String,
    /// The backups that are there, **newest last**.
    pub backups: Vec<String>,
    /// Why the rc file could **not** be read — and the row is then about a
    /// file the installer would refuse, so `status` and `install` agree.
    pub problem: Option<String>,
}

/// The status of every shell — **computed**, so a test can read it.
pub fn statuses(ctx: &Ctx, home: &Path) -> Result<Vec<ShellStatus>, String> {
    let settings = ctx.settings().map_err(|e| e.to_string())?;
    let injection = settings
        .get_str(INJECTION_KEY)
        .unwrap_or("auto")
        .to_string();
    let mut out = Vec::new();
    for shell in Shell::ALL {
        let rc = rc_of(*shell, home);
        // The **same** function the installer reads the file with, so the two
        // commands agree about the same file: a fifo is refused by both, and
        // a link out of the home is read by neither.
        let (text, problem) = match read_rc(&rc, &roots_of(home)) {
            Ok(t) => (t, None),
            Err(e) => (String::new(), Some(e)),
        };
        out.push(ShellStatus {
            shell: shell.name(),
            injection: injection.clone(),
            installed: shell_integration::has_block(&text),
            rc_file: rc.display().to_string(),
            backups: backups_of(&rc)
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            problem,
        });
    }
    Ok(out)
}

/// `emt shell-integration status`.
pub fn status(ctx: &Ctx, home: &Path) -> Output {
    let rows = match statuses(ctx, home) {
        Ok(r) => r,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };

    if ctx.json {
        let value = serde_json::json!({
            "shells": rows.iter().map(|r| serde_json::json!({
                "shell": r.shell,
                "injection": r.injection,
                "installed": r.installed,
                "rc_file": r.rc_file,
                "backups": r.backups,
                "problem": r.problem,
            })).collect::<Vec<_>>(),
        });
        return Output::data(
            serde_json::to_string_pretty(&value).unwrap_or_default(),
            EXIT_OK,
        );
    }

    // The columns are as wide as the **widest** row: a path that is cut off
    // is a path nobody can copy, and fish's rc file is under
    // `~/.config/fish`, which is longer than bash's.
    let shell_w = rows
        .iter()
        .map(|r| r.shell.len())
        .chain(std::iter::once("SHELL".len()))
        .max()
        .unwrap_or(5);
    let injection_w = rows
        .iter()
        .map(|r| r.injection.len())
        .chain(std::iter::once("INJECTION".len()))
        .max()
        .unwrap_or(9);
    let rc_w = rows
        .iter()
        .map(|r| r.rc_file.len())
        .chain(std::iter::once("RC FILE".len()))
        .max()
        .unwrap_or(7);

    let mut text = String::new();
    text.push_str(&format!(
        "{:<shell_w$} {:<injection_w$} {:<6} {:<rc_w$} {}\n",
        "SHELL", "INJECTION", "BLOCK", "RC FILE", "BACKUPS"
    ));
    for r in &rows {
        text.push_str(&format!(
            "{:<shell_w$} {:<injection_w$} {:<6} {:<rc_w$} {}\n",
            r.shell,
            r.injection,
            if r.installed { "yes" } else { "no" },
            r.rc_file,
            r.backups.len()
        ));
    }
    // A row whose file could not be read says so: the installer would refuse
    // the same file, and a row that says "no" without a reason is a row that
    // hides a refusal.
    for r in &rows {
        if let Some(problem) = &r.problem {
            text.push_str(&format!("note: {}: {problem}\n", r.shell));
        }
    }
    Output::data(text, EXIT_OK)
}

/// `emt shell-integration print <shell>` — the snippet for a **remote**
/// host.
///
/// The program never writes to a remote host: the SSH session cannot inject
/// anything without typing into the person's shell, and a program that types
/// into a remote shell on its own is a program nobody can trust there. So the
/// snippet is **printed**, and the person puts it there.
pub fn print_snippet(shell: Shell) -> Output {
    Output::data(remote_block(shell), EXIT_OK)
}

/// `emt shell-integration print <shell>` — the **JSON** form.
///
/// The snippet is **data** like everything else, and a script that asks for
/// JSON gets JSON: the raw block is not a document a script can parse.
pub fn print_snippet_with(ctx: &Ctx, shell: Shell) -> Output {
    if !ctx.json {
        return print_snippet(shell);
    }
    let value = serde_json::json!({
        "shell": shell.name(),
        "remote": true,
        "snippet": remote_block(shell),
    });
    Output::data(
        serde_json::to_string_pretty(&value).unwrap_or_default(),
        EXIT_OK,
    )
}

/// The **diff** of a change to an rc file, and the file the diff is about.
///
/// And the diff names the file that is **really** written — the **target** of
/// a symlink.
fn diff_of(
    rc: &Path,
    current: &str,
    planned: &str,
    roots: &[PathBuf],
) -> Result<(String, PathBuf), ShellIntegrationError> {
    let resolved = shell_integration::resolve_within(rc, roots)?;
    let name = resolved.target.display().to_string();
    let diff = unified_diff_named(current, planned, &name, &name);
    Ok((diff, resolved.target))
}

/// The facts of a change to an rc file — so that the **text** and the
/// **JSON** are two renderings of one answer and not two answers.
///
/// The `--json` flag is a contract for scripts: a script that asks for JSON
/// and gets a diff cannot parse it, so the three commands that could be
/// asked for JSON have to answer with it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    /// The shell's own name.
    shell: &'static str,
    /// The rc file the command is about.
    rc_file: String,
    /// The file that is really written — the target of a symlink.
    target: String,
    /// The diff of the change.
    diff: String,
    /// Whether anything was written.
    written: bool,
    /// The script the block points at.
    script: Option<String>,
    /// The backup that was written.
    backup: Option<String>,
    /// The note about the file the shell reads.
    note: Option<String>,
    /// The sentence the human form ends with.
    message: String,
}

impl Change {
    /// The **JSON** form — the contract a script reads.
    fn to_json(&self) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "shell": self.shell,
            "rc_file": self.rc_file,
            "target": self.target,
            "diff": self.diff,
            "written": self.written,
            "script": self.script,
            "backup": self.backup,
            "note": self.note,
            "message": self.message,
        }))
        .unwrap_or_default()
    }
}

/// `emt shell-integration install <shell>`.
///
/// The diff is printed either way; **without `--yes` nothing is written**.
///
/// ## The script the block points at
///
/// The block sources a script, and the script has to be **there**: a block
/// that points at a file that does not exist is an **inert** block — the
/// shell starts cleanly, the integration is silently absent, and the command
/// said it was installed. The scripts were written in exactly one place in
/// the tree — the **window's** start-up — so a person who only ever used the
/// command never got them.
///
/// So the installer writes the script it points at, into the directory the
/// block names, **before** the rc file: the script is there before the block
/// that uses it is. Without `--yes` nothing is written — not the block and
/// not the script — and the note says where the script would go.
pub fn install(ctx: &Ctx, shell: Shell, home: &Path) -> Output {
    let dir = match scripts_dir(ctx) {
        Ok(d) => d,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    let script = dir.join(file_name(shell));
    let roots = roots_of(home);
    let rc = rc_of(shell, home);
    // The **refusals** come first: a diff of a file the installer is going
    // to refuse is a diff that promises a change that will not happen.
    if let Err(e) = shell_integration::resolve_within(&rc, &roots) {
        return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
    }
    let current = match read_rc(&rc, &roots) {
        Ok(t) => t,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    let block = install_block(shell, &script);
    let note = shell_integration::login_note(shell);

    let Some(planned) = plan_install(&current, &block) else {
        // The block is **already there**: a second install changes nothing,
        // and saying so is better than writing the same bytes again. The
        // **script** is a separate fact: a block whose script was deleted is
        // an inert block, and the command says so.
        let mut stderr = String::new();
        let mut written = false;
        if !script.exists() {
            if ctx.yes {
                match shell_integration::write_scripts(&dir) {
                    Ok(()) => {
                        written = true;
                        stderr.push_str(&format!(
                            "the script was missing and has been written to {}\n",
                            script.display()
                        ));
                    }
                    Err(e) => {
                        return Output::fault(
                            format!("✗ the script cannot be written to {}: {e}\n", dir.display()),
                            EXIT_CONFIG,
                        )
                    }
                }
            } else {
                stderr.push_str(&format!(
                    "the script {} is missing; run it again with --yes to write it\n",
                    script.display()
                ));
            }
        }
        let change = Change {
            shell: shell.name(),
            rc_file: rc.display().to_string(),
            target: rc.display().to_string(),
            diff: String::new(),
            written,
            script: Some(script.display().to_string()),
            backup: None,
            note: note.clone(),
            message: format!(
                "the shell integration is already installed in {}",
                rc.display()
            ),
        };
        if ctx.json {
            return Output::data(change.to_json(), EXIT_OK);
        }
        return Output {
            stdout: format!("{}\n", change.message),
            stderr,
            code: EXIT_OK,
        };
    };

    let (diff, target) = match diff_of(&rc, &current, &planned, &roots) {
        Ok(d) => d,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    if !ctx.yes {
        let change = Change {
            shell: shell.name(),
            rc_file: rc.display().to_string(),
            target: target.display().to_string(),
            diff: diff.clone(),
            written: false,
            script: Some(script.display().to_string()),
            backup: None,
            note: note.clone(),
            message: format!(
                "nothing was written; run it again with --yes to install it in {}",
                target.display()
            ),
        };
        if ctx.json {
            return Output::data(change.to_json(), EXIT_OK);
        }
        return Output {
            stdout: diff,
            stderr: format!(
                "nothing was written; run it again with --yes to install it in {}\n\
                 the script would be written to {}\n",
                target.display(),
                script.display()
            ) + &login_note(shell),
            code: EXIT_OK,
        };
    }

    // The **script first**: the block must never point at a file that is not
    // there.
    if let Err(e) = shell_integration::write_scripts(&dir) {
        return Output::fault(
            format!("✗ the script cannot be written to {}: {e}\n", dir.display()),
            EXIT_CONFIG,
        );
    }

    match shell_integration::apply_within(&rc, &planned, &roots) {
        Ok(applied) => {
            let backup = applied.backup.as_ref().map(|b| b.display().to_string());
            let change = Change {
                shell: shell.name(),
                rc_file: rc.display().to_string(),
                target: applied.path.display().to_string(),
                diff: diff.clone(),
                written: true,
                script: Some(script.display().to_string()),
                backup: backup.clone(),
                note: note.clone(),
                message: format!(
                    "installed the shell integration in {}",
                    applied.path.display()
                ),
            };
            if ctx.json {
                return Output::data(change.to_json(), EXIT_OK);
            }
            let mut stdout = diff;
            stdout.push_str(&format!("✓ {}\n", change.message));
            stdout.push_str(&format!("  script: {}\n", script.display()));
            if let Some(backup) = &applied.backup {
                stdout.push_str(&format!("  backup: {}\n", backup.display()));
            }
            Output {
                stdout,
                stderr: login_note(shell),
                code: EXIT_OK,
            }
        }
        Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    }
}

/// `emt shell-integration uninstall <shell>`.
///
/// The diff is printed either way; **without `--yes` nothing is written**.
pub fn uninstall(ctx: &Ctx, shell: Shell, home: &Path) -> Output {
    let roots = roots_of(home);
    let rc = rc_of(shell, home);
    // The **refusals** come first — the same rule as the install's.
    if let Err(e) = shell_integration::resolve_within(&rc, &roots) {
        return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG);
    }
    let current = match read_rc(&rc, &roots) {
        Ok(t) => t,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };

    let Some(planned) = plan_uninstall(&current) else {
        let change = Change {
            shell: shell.name(),
            rc_file: rc.display().to_string(),
            target: rc.display().to_string(),
            diff: String::new(),
            written: false,
            script: None,
            backup: None,
            note: None,
            message: format!("there is no Emuterra block in {}", rc.display()),
        };
        if ctx.json {
            return Output::data(change.to_json(), EXIT_OK);
        }
        return Output::data(format!("{}\n", change.message), EXIT_OK);
    };

    let (diff, target) = match diff_of(&rc, &current, &planned, &roots) {
        Ok(d) => d,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    };
    if !ctx.yes {
        let change = Change {
            shell: shell.name(),
            rc_file: rc.display().to_string(),
            target: target.display().to_string(),
            diff: diff.clone(),
            written: false,
            script: None,
            backup: None,
            note: None,
            message: format!(
                "nothing was written; run it again with --yes to remove it from {}",
                target.display()
            ),
        };
        if ctx.json {
            return Output::data(change.to_json(), EXIT_OK);
        }
        return Output {
            stdout: diff,
            stderr: format!(
                "nothing was written; run it again with --yes to remove it from {}\n",
                target.display()
            ),
            code: EXIT_OK,
        };
    }

    match shell_integration::apply_within(&rc, &planned, &roots) {
        Ok(applied) => {
            let backup = applied.backup.as_ref().map(|b| b.display().to_string());
            let change = Change {
                shell: shell.name(),
                rc_file: rc.display().to_string(),
                target: applied.path.display().to_string(),
                diff: diff.clone(),
                written: true,
                script: None,
                backup: backup.clone(),
                note: None,
                message: format!(
                    "removed the shell integration from {}",
                    applied.path.display()
                ),
            };
            if ctx.json {
                return Output::data(change.to_json(), EXIT_OK);
            }
            let mut stdout = diff;
            stdout.push_str(&format!("✓ {}\n", change.message));
            if let Some(backup) = &applied.backup {
                stdout.push_str(&format!("  backup: {}\n", backup.display()));
            }
            Output::data(stdout, EXIT_OK)
        }
        Err(e) => Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
    }
}

/// The text of an rc file — the empty string when there is no file.
///
/// A file that is **not UTF-8** is a fault: the installer writes text, and a
/// file it cannot read is a file it cannot edit without losing the bytes it
/// did not understand.
fn read_rc(path: &Path, roots: &[PathBuf]) -> Result<String, String> {
    shell_integration::read_rc_within(path, roots).map_err(|e| e.to_string())
}

/// The **backups** of an rc file — the files beside it whose name starts with
/// the rc file's name and the backup suffix.
///
/// They are listed in the order the directory gives them, which is **not** the
/// order they were made in: the name carries the stamp, and the stamp is
/// what says which is older. The listing sorts by name, so the order is the
/// order of the stamps.
fn backups_of(path: &Path) -> Vec<PathBuf> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let prefix = format!("{name}{}", shell_integration::BACKUP_SUFFIX);
    let Ok(entries) = std::fs::read_dir(parent) else {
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
