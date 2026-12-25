//! The **shell-integration panel**.
//!
//! *Terminal → Shell integration…* opens a panel with three things:
//!
//! 1. the **status** of every shell — the same facts `emt
//!    shell-integration status` prints;
//! 2. the **snippet** a person puts on a **remote** host, with a *Copy*
//!    button — the program never writes to a remote host;
//! 3. the **diff** of the change that *Install* or *Uninstall* would make,
//!    and the two buttons that make it.
//!
//! ## The panel and the command are **one** answer
//!
//! The panel calls the **same** functions in `emuterra-session` that
//! `emt shell-integration` calls — [`plan_install`], [`apply_within`],
//! [`resolve_within`], [`read_rc_within`], [`install_block`],
//! [`remote_block`] — and it writes the two files in the **same order**: the
//! **script first**, the rc file **second**. So the bytes the window writes
//! and the bytes the command writes are the same bytes, and the test that
//! says so is in `crates/emuterra-ui/tests/shell_integration_dialog.rs`.
//!
//! ## The diff comes **first**
//!
//! The panel shows the diff of the change **before** the button is pressed,
//! and *Install* is **not** the default button: a panel whose default writes
//! to a file is a panel where a stray `Enter` writes to a file. The default
//! is *Close*.
//!
//! ## The panel is a **form over the existing rows**
//!
//! One [`ModalRow::List`] for the shells, one for the diff, one for the
//! snippet, and one [`ModalRow::Buttons`]. **No new row kind**: the lists are
//! the lists the *SSH config diagnostics* panel uses, and a list a person can
//! already use is a list that needs no new gesture.
//!
//! ## No real dotfile is touched
//!
//! Every path this panel touches comes from [`ShellIntegrationEnv`], and the
//! tests build that environment out of a **temporary home**. The panel never
//! asks the operating system for a home itself — the window does that and
//! hands it over — so a test cannot read the developer's own `~/.bashrc` by
//! accident.

use std::path::{Path, PathBuf};

use emuterra_session::shell_integration::{
    apply_within, file_name, has_block, install_block, plan_install, plan_uninstall, rc_file_with,
    read_rc_within, remote_block, resolve_within, unified_diff_named, write_scripts, Shell,
};
use emuterra_session::tr;

use crate::modal::{ListItem, Modal, ModalButton, ModalRow};

/// The title of the panel.
pub const TITLE: &str = "shell-integration.title";

/// The key of the list that holds the **shells** and their status.
pub const SHELLS_KEY: &str = "shells";

/// The key of the list that holds the **diff**.
pub const DIFF_KEY: &str = "diff";

/// The key of the list that holds the **remote snippet**.
pub const SNIPPET_KEY: &str = "snippet";

/// The key of the button that copies the snippet to the clipboard.
pub const COPY: &str = "copy";

/// The key of the button that installs the block.
pub const INSTALL: &str = "install";

/// The key of the button that removes the block.
pub const UNINSTALL: &str = "uninstall";

/// The key of the button that closes the panel.
pub const CLOSE: &str = "close";

/// The settings key that says whether the **local** shell is started with the
/// scripts.
const INJECTION_KEY: &str = "terminal.shell_integration";

/// Why the shell-integration panel could not do what it was asked.
///
/// Each variant is **one** refusal of the panel, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellIntegrationError {
    /// The shell has no settings of its own to write.
    NoSettings,
    /// The scripts were not written.
    ScriptNotWritten {
        /// Where the scripts should have gone.
        where_: String,
        /// The reason the writer gave.
        why: String,
    },
    /// The rc file was refused or could not be read or written.
    Refused {
        /// The reason the writer gave.
        reason: String,
    },
}

impl std::fmt::Display for ShellIntegrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSettings => f.write_str(&tr!("shell-integration.no-settings")),
            Self::ScriptNotWritten { where_, why } => f.write_str(&tr!(
                "shell-integration.script-not-written",
                "where" => where_.as_str(),
                "why" => why.as_str(),
            )),
            Self::Refused { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ShellIntegrationError {}

impl From<ShellIntegrationError> for String {
    fn from(error: ShellIntegrationError) -> String {
        error.to_string()
    }
}

/// Everything the panel needs to know about the world.
///
/// It is **one** value and not two parameters, because a caller that passed a
/// home from one place and a settings file from another could install a block
/// that points at a script nobody wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellIntegrationEnv {
    /// The person's **home** directory — the root the rc files live in.
    pub home: PathBuf,
    /// The **settings file**, when the window knows it.
    ///
    /// The scripts are written **beside** it, so a panel without a settings
    /// file cannot name the script its block points at — and it says so
    /// rather than writing a block that points nowhere.
    pub settings_path: Option<PathBuf>,
}

/// What the panel knows about one shell.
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
    /// How many **backups** of that file are there.
    pub backups: usize,
    /// Why the rc file could **not** be read — and the row is then about a
    /// file the installer would refuse, so the panel and the command agree.
    pub problem: Option<String>,
}

/// The change the panel is about to make — or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingChange {
    /// Whether the change is an **install** (`true`) or an **uninstall**.
    pub install: bool,
    /// The file the change is about — the **target** of a symlink, when the
    /// rc file is one.
    pub path: String,
    /// The diff's lines. Empty when there is nothing to change.
    pub diff: Vec<String>,
    /// Why the change could **not** be worked out — the file could not be
    /// read, or it is one the installer refuses.
    ///
    /// The panel says it **instead of** a diff: a diff of a file the
    /// installer is going to refuse is a diff that promises a change that
    /// will not happen.
    pub problem: Option<String>,
}

/// The panel's model.
pub struct ShellIntegrationPanel {
    env: ShellIntegrationEnv,
    shell: Shell,
    statuses: Vec<ShellStatus>,
    change: PendingChange,
}

impl ShellIntegrationPanel {
    /// The panel for this environment, about **bash**.
    ///
    /// Bash is the first shell of [`Shell::ALL`] and the panel starts there:
    /// a panel that opened with nothing chosen would be a panel whose first
    /// key press is a choice.
    pub fn new(env: ShellIntegrationEnv) -> Self {
        let shell = Shell::ALL[0];
        let statuses = statuses_of(&env);
        let change = pending_change(&env, shell);
        Self {
            env,
            shell,
            statuses,
            change,
        }
    }

    /// The shell the panel is about.
    pub fn shell(&self) -> Shell {
        self.shell
    }

    /// The status of every shell — the facts `status` prints.
    pub fn statuses(&self) -> &[ShellStatus] {
        &self.statuses
    }

    /// The change the panel is about to make.
    pub fn change(&self) -> &PendingChange {
        &self.change
    }

    /// The **snippet** for a remote host.
    ///
    /// The same block `emt shell-integration print <shell>` prints, byte
    /// for byte: the program never writes to a remote host, and a person who
    /// wants the integration there puts it there themselves.
    pub fn snippet(&self) -> String {
        remote_block(self.shell)
    }

    /// Chooses the shell the panel is about.
    ///
    /// It answers whether the shell **changed**, because the caller rebuilds
    /// the panel when it did and does nothing when it did not — a panel that
    /// was rebuilt on every key would lose the scroll of its lists.
    pub fn select(&mut self, index: usize) -> bool {
        let Some(shell) = Shell::ALL.get(index).copied() else {
            return false;
        };
        if shell == self.shell {
            return false;
        }
        self.shell = shell;
        self.change = pending_change(&self.env, shell);
        true
    }

    /// The panel itself.
    ///
    /// ## Neither sentence row is a help row
    ///
    /// The catalogue's sites here are the two `Text` rows, and at the code
    /// both carry what the buttons answer, not how to use them. The first
    /// is the **pending change** — or the refusal that names why Install
    /// would not touch the file, or the nothing-to-do state; the diff below
    /// it is unreadable without knowing which way it goes. The second is
    /// the snippet's own boundary: *the program never writes to a remote
    /// host* is the safety rule behind the Copy answer, and a safety
    /// sentence the help toggle can hide is a sentence that will not be
    /// read at the moment someone reaches for the clipboard.
    pub fn modal(&self) -> Modal {
        let rows: Vec<ModalRow> = vec![
            self.shells_row(),
            // The pending change, its refusal or its nothing — `Text`, never
            // a `Help` row: this is what *Install* and *Uninstall* answer.
            self.change_row(),
            list_of(DIFF_KEY, &self.change.diff),
            // The snippet's title carries the safety boundary — *the program
            // never writes to a remote host* — so it stays drawn with the
            // help off.
            ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text: tr!("shell-integration.snippet-title"),
            },
            list_of(SNIPPET_KEY, &self.snippet_lines()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(COPY, tr!("shell-integration.copy")),
                    // **Install** is the action the panel exists for.
                    ModalButton::new(INSTALL, tr!("shell-integration.install")).primary(),
                    // **Uninstall** takes the block back out of the rc file, so
                    // it wears the danger fill.
                    ModalButton::new(UNINSTALL, tr!("shell-integration.uninstall")).danger(),
                    ModalButton::new(CLOSE, tr!("button-close")),
                ],
                // **Not** *Install*. The default is *Close*, because a panel
                // whose default button writes to a file is a panel where a
                // stray `Enter` writes to a file — and the diff is shown
                // above, so the person has seen the change before they press
                // anything.
                selected: 3,
            },
        ];
        Modal::new(tr!(TITLE), rows).with_help_kind("shell-integration-dialog-modal")
    }

    /// Installs the block into the chosen shell's rc file.
    ///
    /// The **same** order the command uses: the refusals first, then the
    /// **script**, then the rc file — so the block never points at a file
    /// that is not there.
    pub fn install(&mut self) -> Result<String, ShellIntegrationError> {
        let env = self.env.clone();
        let shell = self.shell;
        let roots = roots_of(&env);
        let rc = rc_of(&env, shell);
        let script = script_path(&env, shell).ok_or(ShellIntegrationError::NoSettings)?;
        resolve_within(&rc, &roots).map_err(|e| ShellIntegrationError::Refused {
            reason: e.to_string(),
        })?;
        let current = read_rc_within(&rc, &roots).map_err(|e| ShellIntegrationError::Refused {
            reason: e.to_string(),
        })?;
        let block = install_block(shell, &script);
        let Some(planned) = plan_install(&current, &block) else {
            // The block is **already there**: a second install changes
            // nothing. The **script** is a separate fact — a block whose
            // script was deleted is an inert block, and the panel says so.
            if !script.exists() {
                let dir = scripts_dir(&env).ok_or(ShellIntegrationError::NoSettings)?;
                write_scripts(&dir).map_err(|e| ShellIntegrationError::ScriptNotWritten {
                    where_: dir.display().to_string(),
                    why: e.to_string(),
                })?;
            }
            self.refresh();
            return Ok(tr!(
                "shell-integration.already-installed",
                "path" => rc.display().to_string().as_str()
            ));
        };
        let dir = scripts_dir(&env).ok_or(ShellIntegrationError::NoSettings)?;
        write_scripts(&dir).map_err(|e| ShellIntegrationError::ScriptNotWritten {
            where_: dir.display().to_string(),
            why: e.to_string(),
        })?;
        let applied =
            apply_within(&rc, &planned, &roots).map_err(|e| ShellIntegrationError::Refused {
                reason: e.to_string(),
            })?;
        self.refresh();
        Ok(tr!(
            "shell-integration.installed",
            "path" => applied.path.display().to_string().as_str()
        ))
    }

    /// Removes the block from the chosen shell's rc file.
    ///
    /// The refusals come first, the same rule the install's does.
    pub fn uninstall(&mut self) -> Result<String, ShellIntegrationError> {
        let env = self.env.clone();
        let shell = self.shell;
        let roots = roots_of(&env);
        let rc = rc_of(&env, shell);
        resolve_within(&rc, &roots).map_err(|e| ShellIntegrationError::Refused {
            reason: e.to_string(),
        })?;
        let current = read_rc_within(&rc, &roots).map_err(|e| ShellIntegrationError::Refused {
            reason: e.to_string(),
        })?;
        let Some(planned) = plan_uninstall(&current) else {
            self.refresh();
            return Ok(tr!(
                "shell-integration.nothing-to-remove-at",
                "path" => rc.display().to_string().as_str()
            ));
        };
        let applied =
            apply_within(&rc, &planned, &roots).map_err(|e| ShellIntegrationError::Refused {
                reason: e.to_string(),
            })?;
        self.refresh();
        Ok(tr!(
            "shell-integration.removed",
            "path" => applied.path.display().to_string().as_str()
        ))
    }

    /// Reads the world again: the status of every shell and the pending
    /// change.
    fn refresh(&mut self) {
        self.statuses = statuses_of(&self.env);
        self.change = pending_change(&self.env, self.shell);
    }

    /// The list of the shells, with the chosen one **selected**.
    fn shells_row(&self) -> ModalRow {
        let items: Vec<ListItem> = self
            .statuses
            .iter()
            .map(|status| ListItem::new(status.shell, status_detail(status)))
            .collect();
        let mut row = ModalRow::list(SHELLS_KEY, items);
        if let ModalRow::List { selected, .. } = &mut row {
            *selected = self.shell_index();
        }
        row
    }

    /// The index of the chosen shell in [`Shell::ALL`].
    fn shell_index(&self) -> usize {
        Shell::ALL
            .iter()
            .position(|s| *s == self.shell)
            .unwrap_or(0)
    }

    /// The title of the **pending change**: what the buttons would do.
    /// The change line as a row: the refusal is a warning bar, "nothing
    /// to do" a plain one, and the pending change is a section header over the
    /// diff.
    fn change_row(&self) -> ModalRow {
        let text = self.change_title();
        if self.change.problem.is_some() {
            ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text,
            }
        } else if self.change.diff.is_empty() {
            ModalRow::InfoBar {
                tone: crate::modal::Tone::Plain,
                text,
            }
        } else {
            ModalRow::Heading(text)
        }
    }

    fn change_title(&self) -> String {
        // A file the installer would **refuse** says so, and it says it
        // instead of a diff: a diff of a file that is going to be refused is
        // a diff that promises a change that will not happen.
        if let Some(problem) = &self.change.problem {
            return problem.clone();
        }
        if self.change.diff.is_empty() {
            return if self.change.install {
                tr!("shell-integration.nothing-to-install")
            } else {
                tr!("shell-integration.nothing-to-remove")
            };
        }
        if self.change.install {
            tr!(
                "shell-integration.pending-install",
                "path" => self.change.path.as_str()
            )
        } else {
            tr!(
                "shell-integration.pending-uninstall",
                "path" => self.change.path.as_str()
            )
        }
    }

    /// The snippet's lines.
    fn snippet_lines(&self) -> Vec<String> {
        self.snippet().lines().map(str::to_string).collect()
    }
}

/// A list of lines, as the panel draws them.
///
/// The number of lines it shows is the schema's own (`ui.dialog_list_rows`),
/// and the list is built by [`ModalRow::list`] so the painter and the panel
/// cannot disagree about how many items are on the screen.
fn list_of(key: &str, lines: &[String]) -> ModalRow {
    let items: Vec<ListItem> = lines
        .iter()
        .map(|line| ListItem::new(line.clone(), ""))
        .collect();
    ModalRow::list(key, items)
}

/// The status of one shell, as the **detail** of its row.
///
/// The same facts the command prints, in the same order: the injection, the
/// block, the rc file and the backups.
fn status_detail(status: &ShellStatus) -> String {
    let block = if status.installed {
        tr!("shell-integration.block-yes")
    } else {
        tr!("shell-integration.block-no")
    };
    let facts = tr!(
        "shell-integration.status",
        "mode" => status.injection.as_str(),
        "block" => block.as_str(),
        "path" => status.rc_file.as_str(),
        "backups" => status.backups.to_string().as_str()
    );
    // A row whose file could **not** be read says so: the installer would
    // refuse the same file, and a row that says "not installed" without a
    // reason hides a refusal. The command prints the same note.
    match &status.problem {
        Some(problem) => tr!(
            "shell-integration.status-problem",
            "facts" => facts.as_str(),
            "problem" => problem.as_str()
        ),
        None => facts,
    }
}

/// The status of every shell.
fn statuses_of(env: &ShellIntegrationEnv) -> Vec<ShellStatus> {
    let injection = injection_of(env);
    let roots = roots_of(env);
    Shell::ALL
        .iter()
        .map(|shell| {
            let rc = rc_of(env, *shell);
            // The **same** function the installer reads the file with, so the
            // panel and the command agree about the same file: a fifo is
            // refused by both, and a link out of the home is read by neither.
            let (text, problem) = match read_rc_within(&rc, &roots) {
                Ok(text) => (text, None),
                Err(e) => (String::new(), Some(e.to_string())),
            };
            ShellStatus {
                shell: shell.name(),
                injection: injection.clone(),
                installed: has_block(&text),
                rc_file: rc.display().to_string(),
                backups: backups_of(&rc).len(),
                problem,
            }
        })
        .collect()
}

/// The change that is pending for one shell.
fn pending_change(env: &ShellIntegrationEnv, shell: Shell) -> PendingChange {
    let roots = roots_of(env);
    let rc = rc_of(env, shell);
    // The **refusals** come first: a file the installer is going to refuse
    // has **no** diff — the panel says why instead.
    if let Err(e) = resolve_within(&rc, &roots) {
        return PendingChange {
            install: true,
            path: rc.display().to_string(),
            diff: Vec::new(),
            problem: Some(e.to_string()),
        };
    }
    let current = match read_rc_within(&rc, &roots) {
        Ok(current) => current,
        Err(e) => {
            return PendingChange {
                install: true,
                path: rc.display().to_string(),
                diff: Vec::new(),
                problem: Some(e.to_string()),
            }
        }
    };
    let installed = has_block(&current);
    // The **target** of a symlink is the file that is really written, and the
    // diff has to name it.
    let path = resolve_within(&rc, &roots)
        .map(|resolved| resolved.target.display().to_string())
        .unwrap_or_else(|_| rc.display().to_string());
    let (install, diff) = if installed {
        match plan_uninstall(&current) {
            Some(planned) => (false, unified_diff_named(&current, &planned, &path, &path)),
            None => (false, String::new()),
        }
    } else {
        match script_path(env, shell) {
            Some(script) => {
                let block = install_block(shell, &script);
                match plan_install(&current, &block) {
                    Some(planned) => (true, unified_diff_named(&current, &planned, &path, &path)),
                    None => (true, String::new()),
                }
            }
            None => (true, String::new()),
        }
    };
    PendingChange {
        install,
        path,
        diff: diff.lines().map(str::to_string).collect(),
        problem: None,
    }
}

/// Whether the **local** shell is started with the scripts.
///
/// The **schema's** default when there is no settings file, and the file's own
/// value when there is one — the same key the command reads.
fn injection_of(env: &ShellIntegrationEnv) -> String {
    let fallback = || emuterra_session::defaults::default_str(INJECTION_KEY).to_string();
    let Some(path) = env.settings_path.as_ref() else {
        return fallback();
    };
    match emuterra_session::Settings::load(path) {
        Ok(settings) => settings.str_or_default(INJECTION_KEY).to_string(),
        Err(_) => fallback(),
    }
}

/// The **XDG configuration directory**, when there is one.
///
/// It is the directory the person's own shells read their configuration from,
/// and fish reads its rc file out of it — so the panel has to edit the file
/// the shell opens and not the one it assumes.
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
fn roots_of(env: &ShellIntegrationEnv) -> Vec<PathBuf> {
    let mut out = vec![env.home.clone()];
    if let Some(xdg) = xdg_config_home() {
        out.push(xdg);
    }
    out
}

/// The rc file of a shell — the one the shell **reads**.
fn rc_of(env: &ShellIntegrationEnv, shell: Shell) -> PathBuf {
    rc_file_with(shell, &env.home, xdg_config_home().as_deref())
}

/// The directory the **scripts** live in — beside the settings file.
fn scripts_dir(env: &ShellIntegrationEnv) -> Option<PathBuf> {
    env.settings_path
        .as_ref()
        .map(|path| emuterra_session::paths::shell_integration_dir_beside(path))
}

/// The script the block points at.
fn script_path(env: &ShellIntegrationEnv, shell: Shell) -> Option<PathBuf> {
    scripts_dir(env).map(|dir| dir.join(file_name(shell)))
}

/// The **backups** of an rc file — the files beside it whose name starts with
/// the rc file's name and the backup suffix.
fn backups_of(path: &Path) -> Vec<PathBuf> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let prefix = format!(
        "{name}{}",
        emuterra_session::shell_integration::BACKUP_SUFFIX
    );
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|candidate| {
            candidate
                .file_name()
                .map(|name| name.to_string_lossy().starts_with(prefix.as_str()))
                .unwrap_or(false)
        })
        .collect();
    out.sort();
    out
}
