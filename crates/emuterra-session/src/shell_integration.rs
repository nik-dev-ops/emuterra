//! The **shell-integration scripts**.
//!
//! The scripts are **content**, not code in this program: they live in
//! `assets/shell_integration/` as files a person can read, they are compiled
//! into the binary with [`include_str!`] and they are written out on demand
//! into a `shell_integration/` directory **beside `settings.toml`** — never
//! into the person's `~/.bashrc`, and never onto a remote host.
//!
//! ## What a script emits
//!
//! The four `OSC 133` marks, in FinalTerm's letters:
//!
//! | Mark | When |
//! |---|---|
//! | `A` | before the prompt |
//! | `B` | after the prompt — the shell is ready for a command |
//! | `C` | before the command runs |
//! | `D;<exit>` | after the command, with its exit code |
//!
//! ## What a script does **not** do
//!
//! - It does nothing when the shell is **not interactive**.
//! - It does nothing when `TERM` is **`dumb`**.
//! - It does nothing the **second** time it is sourced (a guard variable),
//!   so a person who installs it in `~/.bashrc` *and* starts bash with
//!   `--rcfile` gets one set of marks and not two.
//! - It writes **no file** of the person who runs it: it only prints bytes.
//!
//! ## Why the scripts are files and not strings in the program
//!
//! A shell script that a person can open, read and edit is worth more than
//! one that is a string in a binary — and the program can still ship it
//! exactly, because the file is compiled into the binary and written out
//! byte for byte. `include_str!` is what makes the two the same thing: the
//! file on disk and the bytes in the binary cannot drift, because they are
//! the same bytes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The shells this program knows how to integrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl Shell {
    /// Every shell, in the order the listings show them.
    pub const ALL: &'static [Shell] = &[Shell::Bash, Shell::Zsh, Shell::Fish];

    /// The shell's own name — the word the settings and the commands use.
    pub fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
        }
    }

    /// The shell with that name, or `None` for a name this build does not
    /// know. The comparison is exact: a shell's name is a word, not a
    /// sentence.
    pub fn from_name(name: &str) -> Option<Shell> {
        Shell::ALL.iter().copied().find(|s| s.name() == name)
    }

    /// The script that integrates **this** shell.
    ///
    /// The bytes are the file's, compiled into the binary: what is written
    /// out is what is in `assets/shell_integration/`.
    pub fn script(self) -> &'static str {
        match self {
            Shell::Bash => BASH_SCRIPT,
            Shell::Zsh => ZSH_SCRIPT,
            Shell::Fish => FISH_SCRIPT,
        }
    }
}

/// bash's script.
pub const BASH_SCRIPT: &str = include_str!("../../../assets/shell_integration/bash.sh");

/// PowerShell's script — for **PowerShell 5.1** and for **PowerShell 7**.
///
/// One script for both: the shell's own hooks (the `prompt` function and
/// `PSReadLine`'s `Enter` handler) are the same in the two versions.
pub const POWERSHELL_SCRIPT: &str =
    include_str!("../../../assets/shell_integration/powershell.ps1");

/// zsh's script.
pub const ZSH_SCRIPT: &str = include_str!("../../../assets/shell_integration/zsh.sh");

/// fish's script.
pub const FISH_SCRIPT: &str = include_str!("../../../assets/shell_integration/fish.sh");

/// The file bash is started with: it reads the person's own `~/.bashrc`
/// **first** and the integration **last**, so a shell that loses the
/// person's aliases is a shell nobody wants.
pub const BASH_INIT_SCRIPT: &str = include_str!("../../../assets/shell_integration/bash-init.sh");

/// The file bash is started with when it is a **login** shell.
///
/// A login shell reads its **profile** and not its `~/.bashrc`, and bash
/// **ignores `--rcfile` for a login shell** — so the profile is read here,
/// the way bash itself would read it, and the integration follows it.
pub const BASH_LOGIN_SCRIPT: &str = include_str!("../../../assets/shell_integration/bash-login.sh");

/// The file zsh reads when `ZDOTDIR` points at the scripts' directory.
///
/// zsh reads its startup files from `ZDOTDIR` and from nowhere else, so this
/// file reads the person's own `.zshenv`, `.zprofile` and `.zshrc` — in the
/// order zsh itself reads them — and then the integration.
pub const ZSH_RC_SCRIPT: &str = include_str!("../../../assets/shell_integration/zshrc");

/// The name of PowerShell's script.
pub const POWERSHELL_FILE_NAME: &str = "powershell.ps1";

/// A shell the **plan** can start with the integration.
///
/// [`Shell`] is the shells this program can **install** the integration into:
/// bash, zsh and fish, each of which has an rc file of the person's. This
/// enum is the shells the **plan** can start with the integration, and it
/// has the Windows shells as well:
///
/// | Shell | How the plan integrates it |
/// |---|---|
/// | bash, zsh, fish | the shell is started with a file of its own |
/// | PowerShell 5.1, PowerShell 7 | the shell runs a script of ours |
/// | `cmd.exe` | the plan sets `PROMPT` |
///
/// The three are separate kinds on purpose: `cmd.exe` has **no prompt to
/// hook** — it has a *variable* — and PowerShell has a prompt but no rc file
/// the plan may point at, so the script is run by the shell itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Integration {
    /// bash, zsh or fish — the shell is started with a file of its own.
    Posix(Shell),
    /// PowerShell 5.1 or PowerShell 7 — the shell runs a script of ours.
    PowerShell,
    /// `cmd.exe` — the plan sets `PROMPT`.
    Cmd,
}

impl Integration {
    /// The integration for the **program** a pane runs.
    ///
    /// The program's own **file name** is what says which shell it is:
    /// `bash`, `/bin/bash` and `bash.exe` are all bash, and `powershell`,
    /// `powershell.exe` and `pwsh.exe` are all PowerShell.
    ///
    /// The POSIX names are matched **exactly**, the way
    /// [`Shell::from_name`] matches them: a program called `BASH` is not
    /// bash. The Windows names are matched without regard to case, because
    /// Windows does not care about the case of a file name either.
    pub fn of_program(program: &std::ffi::OsStr) -> Option<Integration> {
        let name = std::path::Path::new(program).file_stem()?.to_str()?;
        if let Some(shell) = Shell::from_name(name) {
            return Some(Integration::Posix(shell));
        }
        match name.to_ascii_lowercase().as_str() {
            "powershell" | "pwsh" => Some(Integration::PowerShell),
            "cmd" => Some(Integration::Cmd),
            _ => None,
        }
    }

    /// The shell's own name — the word the settings and the commands use.
    pub fn name(self) -> &'static str {
        match self {
            Integration::Posix(shell) => shell.name(),
            Integration::PowerShell => "powershell",
            Integration::Cmd => "cmd",
        }
    }

    /// The script that integrates **this** shell, when it has one.
    ///
    /// `cmd.exe` has none: it is integrated through the `PROMPT` variable
    /// (see [`cmd_prompt_with_marks`]).
    pub fn script(self) -> Option<&'static str> {
        match self {
            Integration::Posix(shell) => Some(shell.script()),
            Integration::PowerShell => Some(POWERSHELL_SCRIPT),
            Integration::Cmd => None,
        }
    }
}

/// The `PROMPT` of `cmd.exe` with the marks and the working directory in it.
///
/// `cmd.exe` has **no prompt to hook**: it prints the value of the `PROMPT`
/// variable and nothing else, and it has no way to be told "a command is
/// about to run". So the integration is the variable itself:
///
/// ```text
/// $E]133;A$E\          the A mark — the prompt starts
/// $E]7;file:///$P$E\   the working directory (OSC 7), with the path of the
///                       current directory ($P)
/// <the person's own prompt>
/// $E]133;B$E\          the B mark — the prompt is ready for a command
/// ```
///
/// `$E` is the escape character and the sequence ends with `ESC \` — the
/// **string terminator**, which is what `cmd.exe` can write: it has no way
/// to write a bell.
///
/// The person's own prompt is **kept**: it is the text between the marks,
/// and it is what the plan reads out of the environment (see
/// [`cmd_prompt_with_marks`]).
///
/// ## What `cmd.exe` cannot do
///
/// It cannot mark the **command**: there is no hook that runs before a
/// command and none that runs after it, so the `C` and the `D` marks are
/// not there. The pane still shows where the prompt is, and `Ctrl+Shift+M`
/// still marks a prompt by hand.
pub fn cmd_prompt_with_marks(own: Option<&str>) -> String {
    let own = own
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("$P$G");
    format!("$E]133;A$E\\$E]7;file:///$P$E\\{own}$E]133;B$E\\")
}

pub fn file_name(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash => "bash.sh",
        Shell::Zsh => "zsh.sh",
        Shell::Fish => "fish.sh",
    }
}

/// The name of bash's init file.
pub const BASH_INIT_FILE_NAME: &str = "bash-init.sh";

/// The name of bash's **login** init file.
pub const BASH_LOGIN_FILE_NAME: &str = "bash-login.sh";

/// The name of zsh's rc file.
///
/// **A dot file**, because zsh reads `$ZDOTDIR/.zshrc` and nothing else: the
/// name is not a choice, it is what zsh looks for.
pub const ZSH_RC_FILE_NAME: &str = ".zshrc";

/// Every file the program writes into the shell-integration directory: the
/// three POSIX scripts, bash's init file and **PowerShell's script**.
pub fn files() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Shell::ALL
        .iter()
        .map(|s| (file_name(*s), s.script()))
        .collect();
    out.push((BASH_INIT_FILE_NAME, BASH_INIT_SCRIPT));
    out.push((POWERSHELL_FILE_NAME, POWERSHELL_SCRIPT));
    out
}

/// The **init files** — the files a shell is *started with*, beside the
/// scripts it is started with.
///
/// They are a list of their own because they are a different kind of thing:
/// `bash.sh` is **sourced** by a shell, and `bash-init.sh` is **read** by
/// bash as the file it starts with. The two are written into the same
/// directory and the second list is what says so.
pub fn init_files() -> Vec<(&'static str, &'static str)> {
    vec![
        (BASH_LOGIN_FILE_NAME, BASH_LOGIN_SCRIPT),
        (ZSH_RC_FILE_NAME, ZSH_RC_SCRIPT),
    ]
}

/// Writes the scripts into `dir`, **atomically** and with the mode `0644`.
///
/// ## Why `0644` and not `0600`
///
/// These are not secrets: they are read by a shell that runs as the person
/// who owns them, and `0600` would be a mode that says "only the owner" for
/// a file that has to be *sourced* — a mode that is right for a key and
/// wrong for a script. The atomic write itself creates the file with `0600`
/// (`emuterra-fsutil`'s own rule), so the mode is set **after** the write;
/// the file is never readable by anybody else in between, because the
/// directory is the person's own.
///
/// ## Why atomic
///
/// A script that is half written is a script that fails to parse, and a
/// shell that fails to parse its rc file loses the person's prompt. The
/// write goes through `emuterra-fsutil`'s atomic write — a temporary file,
/// a sync and a `rename` — so a reader sees the old file or the new one.
///
/// The directory is created if it is not there: the program writes the
/// scripts on demand and the person may have removed the directory.
pub fn write_scripts(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, text) in files().into_iter().chain(init_files()) {
        let path = dir.join(name);
        emuterra_fsutil::write_atomic_detailed(&path, text.as_bytes()).map_err(io::Error::from)?;
        set_readable_by_all(&path)?;
    }
    Ok(())
}

/// The mode the scripts are written with.
///
/// On Unix this is `0644`; on Windows the mode is the read-only flag, and
/// the scripts must stay writable by their owner, so nothing is set there.
#[cfg(unix)]
fn set_readable_by_all(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))
}

/// The mode the scripts are written with — nothing to do on Windows, where
/// the mode is the read-only flag and the file is already writable.
#[cfg(not(unix))]
fn set_readable_by_all(_path: &Path) -> io::Result<()> {
    Ok(())
}

// ===========================================================================
// The **installer**.
//
// ## What it is
//
// The scripts above are **injected**: the local shell is started with them
// and no file of the person is edited. The installer is the **other** way —
// the explicit, reversible one, for a person who wants the integration to be
// there **whatever** starts the shell.
//
// ## The three rules
//
// 1. **One marked block.** The change is one block between
//    [`BLOCK_BEGIN`] and [`BLOCK_END`], so a second install changes nothing
//    and an uninstall removes exactly what the install added.
// 2. **The diff comes first.** Nothing is written without `--yes`, and the
//    backup is written **before** the rc file — a backup taken after the
//    write is a copy of the new file.
// 3. **Two refusals**, and both are the atomic write's own hazard: a
//    file that is **not a regular file** is refused (the write publishes with
//    a `rename`, which **replaces** whatever the path names — an installer
//    pointed at a device would replace it with a regular file), and a
//    **symlink** whose target is **outside the home** is refused (the
//    installer may edit the person's own rc file and nothing else).

/// The **first** line of the block the installer writes.
pub const BLOCK_BEGIN: &str = "# >>> emuterra shell integration >>>";

/// The **last** line of the block the installer writes.
pub const BLOCK_END: &str = "# <<< emuterra shell integration <<<";

/// The middle of a **backup's** name: `<file>.emuterra.bak-<stamp>`.
pub const BACKUP_SUFFIX: &str = ".emuterra.bak-";

/// The directory the script is expected in **on a remote host**.
///
/// The remote host has no configuration directory of ours, so the path is
/// the one a person can create by hand: `~/.emuterra-shell-integration`.
///
/// **The tilde is not used in the shell line.** A `~` inside double quotes
/// is **literal** — `"~/.emuterra"` is a file whose name begins with a tilde,
/// and the test in the line would then always be false. The line uses
/// `$HOME`, which every one of the three shells expands, and the name of the
/// directory without the tilde is [`REMOTE_DIR_SCRIPT_DIR`].
pub const REMOTE_DIR: &str = "~/.emuterra-shell-integration";

/// The directory of the script on a remote host, **without** the tilde — the
/// part that follows `$HOME` in the shell line.
pub const REMOTE_DIR_SCRIPT_DIR: &str = ".emuterra-shell-integration";

/// The rc file of a shell, **inside a home**.
///
/// The names are the shells' own: bash reads `~/.bashrc`, zsh reads
/// `~/.zshrc` and fish reads `~/.config/fish/config.fish`. Nothing else is
/// read — a shell that is started with `--rcfile` (which is what the
/// **injection** does) has no rc file of its own to edit, and the installer's
/// job is the file a person would edit by hand.
///
/// This is the rc file **without** an XDG configuration directory; a caller
/// that knows one asks [`rc_file_with`].
pub fn rc_file(shell: Shell, home: &Path) -> PathBuf {
    rc_file_with(shell, home, None)
}

/// The rc file of a shell, **with** the XDG configuration directory.
///
/// ## Why fish is the only shell this is about
///
/// fish reads `$XDG_CONFIG_HOME/fish/config.fish` when that variable is set
/// and `~/.config/fish/config.fish` only when it is not. The two are
/// **different files**, and an installer that always writes the second writes
/// a file the shell never opens — the integration is silently absent while
/// the command says it is installed.
///
/// bash and zsh read their rc file out of the **home** and nowhere else, so
/// the directory changes nothing for them.
///
/// A **relative** `XDG_CONFIG_HOME` is ignored: the XDG specification says
/// that a relative path must be ignored, and a relative path is a path that
/// depends on the working directory of the shell — a file the installer
/// cannot reason about.
pub fn rc_file_with(shell: Shell, home: &Path, xdg_config_home: Option<&Path>) -> PathBuf {
    match shell {
        Shell::Bash => home.join(".bashrc"),
        Shell::Zsh => home.join(".zshrc"),
        Shell::Fish => match xdg_config_home {
            Some(dir) => dir.join("fish").join("config.fish"),
            None => home.join(".config").join("fish").join("config.fish"),
        },
    }
}

/// The note a shell's install carries when the shell reads **another** file
/// for the case the installer cannot cover.
///
/// A **login** bash reads `~/.bash_profile` (or `~/.bash_login`, or
/// `~/.profile`) and **not** `~/.bashrc`. The installer edits `~/.bashrc`,
/// which is the file the window's own shell is started with, and the person
/// is **told** — a note that names the profile files is the difference
/// between a person who knows and a person who wonders why a login shell has
/// no integration.
pub fn login_note(shell: Shell) -> Option<String> {
    match shell {
        Shell::Bash => Some(
            "a login bash reads ~/.bash_profile (or ~/.bash_login, or ~/.profile) and not \
             ~/.bashrc — the block is in ~/.bashrc"
                .to_string(),
        ),
        Shell::Zsh | Shell::Fish => None,
    }
}

/// The **block** that installs the integration into a local rc file.
///
/// The script's path is the one the program wrote it to (the directory
/// **beside `settings.toml`**), and the line is written so that
/// a shell whose script is **not there** starts anyway: the test is in the
/// line itself, so a missing script is a missing integration and not a shell
/// that prints an error on every start.
///
/// ## Why the path is **quoted**
///
/// See [`quote_for_shell`]: the path is the person's own home, and a home
/// may hold a `"`, a `$` or a `\`.
pub fn install_block(shell: Shell, script: &Path) -> String {
    let path = quote_for_shell(&script.display().to_string());
    let line = match shell {
        Shell::Bash => format!("if [ -f {path} ]; then . {path}; fi"),
        Shell::Zsh => format!("if [ -f {path} ]; then source {path}; fi"),
        Shell::Fish => format!("if test -f {path}; source {path}; end"),
    };
    block(
        &line,
        &format!(
            "remove it with: emt shell-integration uninstall {}",
            shell.name()
        ),
    )
}

/// The **block** a person puts on a **remote** host.
///
/// The script is not there: the remote host has no configuration directory of
/// ours. The path is the one the person creates, and the block says so — and
/// it says **that it is for a remote host**, because the block is otherwise
/// the same shape as the local one and a person who pastes it into their own
/// `~/.bashrc` gets an inert block and no sentence telling them they have the
/// wrong one.
pub fn remote_block(shell: Shell) -> String {
    // The path in the **line** is `$HOME/...` and not `~/...`: a tilde inside
    // double quotes is literal, and the test would then never be true.
    let path = format!("$HOME/{REMOTE_DIR_SCRIPT_DIR}/{}", file_name(shell));
    let path = quote_keeping_dollars(&path);
    let line = match shell {
        Shell::Bash => format!("if [ -f {path} ]; then . {path}; fi"),
        Shell::Zsh => format!("if [ -f {path} ]; then source {path}; fi"),
        Shell::Fish => format!("if test -f {path}; source {path}; end"),
    };
    block(
        &line,
        &format!(
            "for a REMOTE host: the script belongs in {REMOTE_DIR}/{}",
            file_name(shell)
        ),
    )
}

/// Quotes a path for the shell: double quotes, and the four characters that
/// are special **inside** double quotes escaped.
///
/// The four are `\`, `"`, `$` and `` ` `` — the last two because a `$` is a
/// variable and a backquote starts a command substitution. The rule is the
/// same in bash, zsh and fish, which is why one function answers for all
/// three.
///
/// ## Why the path is quoted at all
///
/// The path is the person's own home, and a home may hold a `"`, a `$` or a
/// `\` — the name of a directory is not a shell word. An unquoted path
/// either **breaks the rc file** (a `"` ends the word, the rest of the line
/// is a syntax error, and the person gets a broken shell on every start) or
/// **expands** (a `$` is a variable, and the path the shell looks for is
/// not the path the installer wrote).
fn quote_for_shell(path: &str) -> String {
    double_quote(path, true)
}

/// Quotes a path for the shell and leaves the `$` alone.
///
/// The **remote** block's path is `$HOME/…`, and the `$HOME` has to expand —
/// a `\$HOME` is a literal `$HOME` and the file is never found. Every other
/// character is escaped as in [`quote_for_shell`], and the path that goes
/// through this function is a **constant** of the program, so the one `$` in
/// it is the one that means `HOME`.
fn quote_keeping_dollars(path: &str) -> String {
    double_quote(path, false)
}

/// The one body of the two double-quote helpers: `"`, `\` and the backquote are always
/// escaped; the `$` only when `escape_dollar`, which is what tells them apart.
fn double_quote(path: &str, escape_dollar: bool) -> String {
    let mut out = String::with_capacity(path.len() + 2);
    out.push('"');
    for c in path.chars() {
        if matches!(c, '\\' | '"' | '`') || (escape_dollar && c == '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The block's three parts: the begin marker, a line that says what it is
/// and how to take it away, and the line itself.
fn block(line: &str, note: &str) -> String {
    format!("{BLOCK_BEGIN}\n# Added by Emuterra — {note}.\n{line}\n{BLOCK_END}\n")
}

/// Whether a text **already** carries the block.
///
/// The marker alone is the answer: a file that mentions the marker is a file
/// the installer has been at, and a second install must change nothing.
pub fn has_block(text: &str) -> bool {
    !block_spans(text).is_empty()
}

/// The blocks a text carries — **every** one of them.
///
/// A file may hold the block **twice** (the installer was run twice over a
/// file it had lost track of, or the person pasted the block in twice), and
/// it may hold a **begin marker with no end marker** (a hand-edited file, or
/// one whose write was cut short). Both are facts the tool has to be able to
/// answer, because a person who cannot get out of a broken file with the
/// tool has to edit it by hand — and the tool's whole claim is that it is
/// reversible.
///
/// An **unterminated** block — a begin marker with no end marker — runs to
/// the **end of the file**: the installer appends its block at the end, so a
/// block that was cut short is cut short at the end, and the lines after the
/// marker are the block's own.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockSpan {
    /// The index of the line the **begin** marker is on.
    begin: usize,
    /// The index of the line the **end** marker is on — or the last line of
    /// the file, for an unterminated block.
    end: usize,
    /// Whether the block was **closed** by an end marker.
    terminated: bool,
}

/// The blocks of a text, in the order they are in the file.
fn block_spans(text: &str) -> Vec<BlockSpan> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut spans: Vec<BlockSpan> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim_end() != BLOCK_BEGIN {
            i += 1;
            continue;
        }
        let end = lines[i + 1..]
            .iter()
            .position(|line| line.trim_end() == BLOCK_END)
            .map(|offset| i + 1 + offset);
        match end {
            Some(end) => {
                spans.push(BlockSpan {
                    begin: i,
                    end,
                    terminated: true,
                });
                i = end + 1;
            }
            None => {
                spans.push(BlockSpan {
                    begin: i,
                    end: lines.len().saturating_sub(1),
                    terminated: false,
                });
                break;
            }
        }
    }
    spans
}

/// A text without the given blocks.
fn without_spans(text: &str, spans: &[BlockSpan]) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        if spans.iter().any(|s| i >= s.begin && i <= s.end) {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// The **new** text of an install, or `None` when there is nothing to do.
///
/// `None` means the block is **already there**: the plan is a no-op, and the
/// caller says so instead of writing the same bytes again.
///
/// ## The trailing newline
///
/// A file that does **not** end with a newline gets one before the block: a
/// block that starts in the middle of the last line is not a block, it is
/// corruption. The newline stays behind when the block is removed — the
/// original bytes cannot be restored exactly in that case, and the rule is
/// written down here instead of being discovered by a person whose `~/.bashrc`
/// lost its last newline.
///
/// ## The broken block
///
/// A file with a **begin marker and no end marker** is repaired: the broken
/// block is taken out and a whole one takes its place. The alternative —
/// refusing, and leaving the person to edit the file by hand — is the one
/// outcome this command exists to avoid.
pub fn plan_install(text: &str, block: &str) -> Option<String> {
    let spans = block_spans(text);
    // A **whole** block is there: nothing to do.
    if spans.iter().any(|s| s.terminated) {
        return None;
    }
    // A **broken** block is there: it is taken out and a whole one takes its
    // place.
    let base = without_spans(text, &spans);
    let mut out = String::with_capacity(base.len() + block.len() + 1);
    out.push_str(&base);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(block);
    Some(out)
}

/// The **new** text of an uninstall, or `None` when there is nothing to do.
///
/// `None` means there is **no block** in the file: the uninstall changes
/// nothing, and the caller says so.
///
/// The removal is **exact**: the block's own lines and nothing else, so a
/// file that is installed and then uninstalled is the file it was — byte for
/// byte, when it ended with a newline.
///
/// **Every** block is removed, not only the first one: a file that carries
/// the block twice is a file the tool can get out of, and a file that carries
/// a **broken** block (a begin marker and no end marker) is a file the tool
/// repairs rather than refuses.
pub fn plan_uninstall(text: &str) -> Option<String> {
    let spans = block_spans(text);
    if spans.is_empty() {
        return None;
    }
    Some(without_spans(text, &spans))
}

/// A **unified diff** of two texts — the form `diff -u` prints.
///
/// The names are the generic ones (`a/rc`, `b/rc`); the caller that knows the
/// file's name uses [`unified_diff_named`].
pub fn unified_diff(old: &str, new: &str) -> String {
    unified_diff_named(old, new, "a/rc", "b/rc")
}

/// A **unified diff** of two texts, with the names of the two sides.
///
/// The **empty** string means "there is no difference": a diff that shows
/// nothing is a diff that says the two are the same.
pub fn unified_diff_named(old: &str, new: &str, old_name: &str, new_name: &str) -> String {
    if old == new {
        return String::new();
    }
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let ops = diff_ops(&old_lines, &new_lines);

    let mut out = String::new();
    out.push_str(&format!("--- {old_name}\n+++ {new_name}\n"));

    // The hunks: a change and the three lines around it, and the next change
    // when it is close enough that two hunks would be one.
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Keep(_, _)))
        .map(|(i, _)| i)
        .collect();
    if changed.is_empty() {
        return out;
    }
    let mut start = changed[0];
    let mut end = changed[0];
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for &c in &changed {
        // The number of **unchanged** lines between two changes is
        // `c - end - 1`, and GNU's `diff -u` merges two hunks when there are
        // **six** of them (twice the context) or fewer between them. The
        // comparison is therefore on `c - end - 1` and not on `c - end`:
        // the off-by-one split a gap of exactly six, where GNU merges.
        if c - end > 2 * DIFF_CONTEXT + 1 {
            groups.push((start, end));
            start = c;
        }
        end = c;
    }
    groups.push((start, end));

    for (first, last) in groups {
        let from = first.saturating_sub(DIFF_CONTEXT);
        let to = (last + DIFF_CONTEXT + 1).min(ops.len());
        let old_start = ops[from..to]
            .iter()
            .find_map(|op| match op {
                Op::Keep(o, _) => Some(*o),
                Op::Remove(o) => Some(*o),
                Op::Add(_) => None,
            })
            .unwrap_or(0);
        let new_start = ops[from..to]
            .iter()
            .find_map(|op| match op {
                Op::Keep(_, n) => Some(*n),
                Op::Remove(_) => None,
                Op::Add(n) => Some(*n),
            })
            .unwrap_or(0);
        let old_count = ops[from..to]
            .iter()
            .filter(|op| !matches!(op, Op::Add(_)))
            .count();
        let new_count = ops[from..to]
            .iter()
            .filter(|op| !matches!(op, Op::Remove(_)))
            .count();

        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            old_start + 1,
            old_count,
            new_start + 1,
            new_count
        ));
        for op in &ops[from..to] {
            match op {
                Op::Keep(o, n) => {
                    push_diff_line(&mut out, ' ', &old_lines[*o]);
                    let _ = n;
                }
                Op::Remove(o) => push_diff_line(&mut out, '-', &old_lines[*o]),
                Op::Add(n) => push_diff_line(&mut out, '+', &new_lines[*n]),
            }
        }
    }
    out
}

/// The number of context lines around a change — the number `diff -u` uses.
const DIFF_CONTEXT: usize = 3;

/// One line of a text, with the **newline** it had.
struct DiffLine<'a> {
    text: &'a str,
    newline: bool,
}

/// Splits a text into its lines, remembering which of them ended with a
/// newline.
///
/// The last line of a file that does not end with a newline is the one GNU's
/// diff marks with `\ No newline at end of file`, and a diff that does not
/// mark it is a diff that lies about the file.
fn split_lines(text: &str) -> Vec<DiffLine<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(i) => {
                out.push(DiffLine {
                    text: &rest[..i],
                    newline: true,
                });
                rest = &rest[i + 1..];
            }
            None => {
                out.push(DiffLine {
                    text: rest,
                    newline: false,
                });
                rest = "";
            }
        }
    }
    out
}

/// Writes one line of the diff, and the marker of a line that had no newline.
fn push_diff_line(out: &mut String, prefix: char, line: &DiffLine<'_>) {
    out.push(prefix);
    out.push_str(line.text);
    out.push('\n');
    if !line.newline {
        out.push_str("\\ No newline at end of file\n");
    }
}

/// The **operations** of a diff: the lines that stay, the ones that go and the
/// ones that come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// The line is in both, at these indexes.
    Keep(usize, usize),
    /// The line is only in the old text.
    Remove(usize),
    /// The line is only in the new text.
    Add(usize),
}

/// Whether two lines are **the same line**.
///
/// The newline is part of the line: a file that ends without one and a file
/// that ends with one are **different files**, and a diff that cannot tell
/// them apart is a diff that says "no change" where there was one.
fn same_line(a: &DiffLine<'_>, b: &DiffLine<'_>) -> bool {
    a.text == b.text && a.newline == b.newline
}

/// The diff's operations, computed with the **longest common subsequence**.
///
/// The table is quadratic in the number of lines, so a text that is too big
/// for it is not diffed line by line: the whole old text is removed and the
/// whole new text is added, which is a **correct** diff and a short one.
/// A hundred thousand lines is the bound — an rc file is a handful of lines,
/// and a file that big is not an rc file.
fn diff_ops(old: &[DiffLine<'_>], new: &[DiffLine<'_>]) -> Vec<Op> {
    const MAX_LINES: usize = 100_000;
    if old.len() > MAX_LINES || new.len() > MAX_LINES {
        let mut ops = Vec::with_capacity(old.len() + new.len());
        ops.extend((0..old.len()).map(Op::Remove));
        ops.extend((0..new.len()).map(Op::Add));
        return ops;
    }

    // The table: `table[i][j]` is the length of the longest common
    // subsequence of the old lines from `i` and the new lines from `j`.
    let n = old.len();
    let m = new.len();
    let mut table = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[at(i, j)] = if same_line(&old[i], &new[j]) {
                table[at(i + 1, j + 1)] + 1
            } else {
                table[at(i + 1, j)].max(table[at(i, j + 1)])
            };
        }
    }

    // The walk back: the same choice `diff` makes, and the reason two diffs
    // of the same pair can differ in **which** line moved and not in **how
    // many** lines moved.
    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if same_line(&old[i], &new[j]) {
            ops.push(Op::Keep(i, j));
            i += 1;
            j += 1;
        } else if table[at(i + 1, j)] >= table[at(i, j + 1)] {
            ops.push(Op::Remove(i));
            i += 1;
        } else {
            ops.push(Op::Add(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Remove(i));
        i += 1;
    }
    while j < m {
        ops.push(Op::Add(j));
        j += 1;
    }
    ops
}

/// What the installer refused, and why.
///
/// The two refusals are **named**, because a message that says "the
/// operation failed" sends a person to the wrong place: one of them is about
/// the **file** and one about a **link** that points somewhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellIntegrationError {
    /// The path is **not a regular file** — a fifo, a device, a directory.
    NotARegularFile {
        /// The path that was refused.
        path: PathBuf,
    },
    /// The path is a **symlink** and its target is **outside the home**.
    SymlinkOutsideHome {
        /// The link that was refused.
        path: PathBuf,
        /// Where the link points — the **resolved** path, so the sentence
        /// names the file the person has to look at.
        target: PathBuf,
        /// The home the target had to be inside.
        home: PathBuf,
    },
    /// The chain of symbolic links is longer than the program follows.
    TooManyLinks {
        /// The path that was refused.
        path: PathBuf,
    },
    /// Something else went wrong — and the message says what.
    Io {
        /// The path the failure is about.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
}

impl std::fmt::Display for ShellIntegrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShellIntegrationError::NotARegularFile { path } => write!(
                f,
                "refusing to edit {}: it is not a regular file",
                path.display()
            ),
            ShellIntegrationError::SymlinkOutsideHome { path, target, home } => write!(
                f,
                "refusing to edit {}: it points at {}, which is outside {}",
                path.display(),
                target.display(),
                home.display()
            ),
            ShellIntegrationError::TooManyLinks { path } => write!(
                f,
                "refusing to edit {}: the chain of symbolic links is too long",
                path.display()
            ),
            ShellIntegrationError::Io { path, message } => {
                write!(f, "{}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for ShellIntegrationError {}

/// What an [`apply`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The file that was written — the **target** of a symlink, when the path
    /// was one.
    pub path: PathBuf,
    /// The backup that was written, when there was a file to back up.
    pub backup: Option<PathBuf>,
    /// Whether the path was a **symlink** and its target was followed.
    pub followed_symlink: bool,
}

/// Where a path **really** is, when the installer is about to edit it.
///
/// The path a person typed is not always the file that is written: a
/// `~/.bashrc` that is a **symlink** is edited at its **target**,
/// and the diff has to say which file is edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The file that is written.
    pub target: PathBuf,
    /// Whether the path was a **symlink** and its target was followed.
    pub followed_symlink: bool,
}

/// The refusals happen **here** and not only inside [`apply`], so the caller
/// can ask *before* it prints a diff: a diff of a file the installer is going
/// to refuse is a diff that promises a change that will not happen.
///
/// * a path that is **not a regular file** (a fifo, a device, a directory) is
///   refused — the atomic write publishes with a `rename`, which **replaces**
///   whatever the path names;
/// * a **symlink** whose target is **outside the home** is refused — the
///   installer may edit the person's own rc file and nothing else.
///
/// ## The type of the **target**
///
/// The check is applied to the file the write really lands on and not only to
/// the path the person sees: a `~/.bashrc` that is a **symlink to a fifo** is
/// a fifo as far as the write is concerned, and reading it would **block for
/// ever** — a fifo waits for a writer that never comes. The check is done
/// with the **metadata** and not by opening the file, so the refusal is a
/// sentence and not a hang.
///
/// ## The **ancestors**
///
/// The home is not enough: a `~/.config` that is a **symlink** to a directory
/// outside the home takes the whole chain with it, and the installer would
/// create the missing directories **there**. So the comparison is on the
/// **canonical** form of the path and of every directory above it.
pub fn resolve(path: &Path, home: &Path) -> Result<Resolved, ShellIntegrationError> {
    resolve_within(path, &[home.to_path_buf()])
}

/// The file a path really is — with **several** directories it may live in.
///
/// The directories are the ones the person's own shells read: the **home**,
/// and the **XDG configuration directory** when there is one (fish's rc file
/// is under it, and it is not necessarily under the home). A file outside
/// every one of them is refused, and the file inside one of them is the
/// person's own.
pub fn resolve_within(path: &Path, roots: &[PathBuf]) -> Result<Resolved, ShellIntegrationError> {
    let meta = fs::symlink_metadata(path).ok();
    match &meta {
        Some(m) if m.file_type().is_symlink() => {
            // The **whole** chain is followed: a link to a link is a link to
            // the file at the end of it, and the atomic write publishes with
            // a `rename`, which **replaces** the name it is given — a chain
            // that was followed for one hop only had its **inner** link
            // replaced by a regular file, and the file at the end of the
            // chain never got the block.
            let (resolved, followed) = follow_links(path)?;
            let real = canonical_deepest(&resolved);
            if !is_inside_any(&resolved, roots) {
                return Err(ShellIntegrationError::SymlinkOutsideHome {
                    path: path.to_path_buf(),
                    target: real,
                    home: roots.first().cloned().unwrap_or_default(),
                });
            }
            if let Ok(m) = fs::metadata(&resolved) {
                if !m.is_file() {
                    return Err(ShellIntegrationError::NotARegularFile {
                        path: path.to_path_buf(),
                    });
                }
            }
            Ok(Resolved {
                target: resolved,
                followed_symlink: followed,
            })
        }
        Some(m) if !m.is_file() => Err(ShellIntegrationError::NotARegularFile {
            path: path.to_path_buf(),
        }),
        _ => {
            // The file is a plain file (or not there yet) — but one of the
            // **directories above it** may be a symlink out of the home, and
            // the installer creates the missing ones.
            let real = canonical_deepest(path);
            if !is_inside_any(path, roots) {
                return Err(ShellIntegrationError::SymlinkOutsideHome {
                    path: path.to_path_buf(),
                    target: real,
                    home: roots.first().cloned().unwrap_or_default(),
                });
            }
            Ok(Resolved {
                target: path.to_path_buf(),
                followed_symlink: false,
            })
        }
    }
}

/// The **text** of an rc file — the empty string when there is no file.
///
/// The file is **resolved** first, so the two refusals hold here as well: a
/// fifo is refused with a sentence instead of blocking the command for ever
/// on the read, and a link that points out of the home is not read at all.
///
/// A file that is **not UTF-8** is a fault: the installer writes text, and a
/// file it cannot read is a file it cannot edit without losing the bytes it
/// did not understand.
pub fn read_rc(path: &Path, home: &Path) -> Result<String, ShellIntegrationError> {
    read_rc_within(path, &[home.to_path_buf()])
}

/// The **text** of an rc file, with **several** directories it may live in.
pub fn read_rc_within(path: &Path, roots: &[PathBuf]) -> Result<String, ShellIntegrationError> {
    let resolved = resolve_within(path, roots)?;
    match fs::read(&resolved.target) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| ShellIntegrationError::Io {
            path: resolved.target.clone(),
            message: "it is not valid UTF-8 and cannot be edited".to_string(),
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(ShellIntegrationError::Io {
            path: resolved.target.clone(),
            message: format!("it cannot be read: {e}"),
        }),
    }
}

/// The number of symbolic links a chain may have before it is refused.
///
/// A chain of links is followed to its end, and a chain that does not end is
/// a **loop** — a file that points at itself, directly or through others.
/// The program refuses it rather than following it for ever.
const MAX_LINK_HOPS: usize = 40;

/// Follows the chain of symbolic links a path is, and answers the **last**
/// path of it.
///
/// The chain is followed **one link at a time** and with the link's own
/// `read_link`, and not with a canonicalization: the canonical form of a
/// path on Windows carries a `\\?\` prefix, and a path that is handed back
/// to a caller is a path the caller can show to a person.
///
/// A **relative** link is resolved against the directory of the link that
/// holds it, which is what the kernel does.
fn follow_links(path: &Path) -> Result<(PathBuf, bool), ShellIntegrationError> {
    let mut current = path.to_path_buf();
    let mut followed = false;
    for _ in 0..MAX_LINK_HOPS {
        let Ok(meta) = fs::symlink_metadata(&current) else {
            break;
        };
        if !meta.file_type().is_symlink() {
            break;
        }
        followed = true;
        let link = fs::read_link(&current).map_err(|e| ShellIntegrationError::Io {
            path: current.clone(),
            message: format!("the link cannot be read: {e}"),
        })?;
        current = if link.is_absolute() {
            link
        } else {
            current
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(link)
        };
    }
    // The chain must have **ended**: a path that is still a link after the
    // last hop is a loop.
    if fs::symlink_metadata(&current)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(ShellIntegrationError::TooManyLinks {
            path: path.to_path_buf(),
        });
    }
    Ok((current, followed))
}

/// Writes `new` into `path`: the **backup first**, then the atomic write.
///
/// ## The order is the rule
///
/// The backup is written **before** the rc file, because a backup taken after
/// the write is a copy of the **new** file — a backup that cannot restore
/// what was there.
///
/// ## The backup's name
///
/// `<file>.emuterra.bak-<YYYYMMDD-HHMMSS>` — a **new** name each time. Two
/// installs in the same second must not overwrite one another's backup, so a
/// name that is taken gets a counter: `.emuterra.bak-20261021-101500-2`. The
/// rotation's `*.retired-<date>` rule is the same rule.
///
/// ## The mode
///
/// The file keeps the mode it had. `emuterra-fsutil`'s atomic write creates
/// the file with `0600` (its own rule), so the mode is set **after** the
/// write — a person's `~/.bashrc` that was `0644` stays `0644`, and one that
/// was `0600` stays `0600`.
///
/// ## The two refusals
///
/// See [`ShellIntegrationError`].
pub fn apply(path: &Path, new: &str, home: &Path) -> Result<Applied, ShellIntegrationError> {
    apply_within(path, new, &[home.to_path_buf()])
}

/// Writes `new` into `path`, with **several** directories it may live in.
///
/// See [`apply`] for the rules: the backup first, the mode kept, the atomic
/// write through `emuterra-fsutil`.
pub fn apply_within(
    path: &Path,
    new: &str,
    roots: &[PathBuf],
) -> Result<Applied, ShellIntegrationError> {
    let resolved = resolve_within(path, roots)?;
    let target = resolved.target;
    let followed_symlink = resolved.followed_symlink;

    // The parent of the rc file may not be there: fish's is
    // `~/.config/fish`, and a machine that has never run fish has no such
    // directory.
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| ShellIntegrationError::Io {
                path: parent.to_path_buf(),
                message: format!("the directory cannot be created: {e}"),
            })?;
        }
    }

    // The mode of the file that is there — and `0644` for a file that is not
    // there yet, because an rc file is not a secret.
    let mode = fs::metadata(&target).ok().map(|m| mode_of(&m));

    // The backup, **before** the write.
    let backup = if target.exists() {
        let backup_path = unique_backup_path(&target, &stamp_now());
        emuterra_fsutil::copy_atomic_detailed(&target, &backup_path).map_err(|e| {
            ShellIntegrationError::Io {
                path: backup_path.clone(),
                message: format!("the backup cannot be written: {e}"),
            }
        })?;
        if let Some(mode) = mode {
            set_mode(&backup_path, mode);
        }
        Some(backup_path)
    } else {
        None
    };

    emuterra_fsutil::write_atomic_detailed(&target, new.as_bytes()).map_err(|e| {
        ShellIntegrationError::Io {
            path: target.clone(),
            message: format!("the file cannot be written: {e}"),
        }
    })?;
    set_mode(&target, mode.unwrap_or(0o644));

    Ok(Applied {
        path: target,
        backup,
        followed_symlink,
    })
}

/// Whether a path is **inside** a home.
///
/// The comparison is on the **canonical** paths, so a home that is itself a
/// link is compared with what it really is, and a target that does not exist
/// yet is compared through its **deepest existing ancestor** — the
/// directories above it are the ones that decide where the file lands.
/// Whether a path is inside **one** of the directories it may live in.
///
/// The comparison is on the **canonical** paths, so a home that is itself a
/// link is compared with what it really is, and a target that does not exist
/// yet is compared through its **deepest existing ancestor** — the
/// directories above it are the ones that decide where the file lands.
fn is_inside_any(path: &Path, roots: &[PathBuf]) -> bool {
    let real = canonical_deepest(path);
    roots
        .iter()
        .any(|root| real.starts_with(canonical_deepest(root)))
}

/// The canonical form of a path whose **last** directories may not be there.
///
/// A path that does not exist cannot be canonicalized, and the directories
/// **above** it are what decide where a file lands: `~/.config` that is a
/// symlink to a directory outside the home takes `~/.config/fish/config.fish`
/// with it. So the walk goes up until it finds a directory that **is** there,
/// canonicalizes **that** — which resolves every symlink on the way — and
/// puts the rest of the name back on top of it.
fn canonical_deepest(path: &Path) -> PathBuf {
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(real) = fs::canonicalize(&current) {
            let mut out = real;
            for name in rest.iter().rev() {
                out.push(name);
            }
            return out;
        }
        let Some(name) = current.file_name().map(|n| n.to_os_string()) else {
            return path.to_path_buf();
        };
        let Some(parent) = current.parent().map(|p| p.to_path_buf()) else {
            return path.to_path_buf();
        };
        rest.push(name);
        current = parent;
    }
}

/// The **mode** of a file, on the platforms that have one.
#[cfg(unix)]
fn mode_of(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o7777
}

/// The mode of a file — nothing to read on Windows, where the read-only flag
/// is the only mode there is.
#[cfg(not(unix))]
fn mode_of(_meta: &fs::Metadata) -> u32 {
    0o644
}

/// Sets the mode of a file.
#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

/// Sets the mode of a file — nothing to do on Windows.
#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

/// The **stamp** of a backup's name: `YYYYMMDD-HHMMSS`, in UTC.
///
/// The calendar is **computed** and not tabulated, and it is UTC because the
/// name is a stamp and not a local time: two machines in two time zones must
/// not write the same name for two different files.
fn stamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The **date** of a number of days since the epoch — the civil date.
///
/// The algorithm is Howard Hinnant's: the days since the epoch are turned
/// into a year, a month and a day without a table and without a leap-year
/// rule of its own.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The backup's path — a **new** name every time.
///
/// A name that is taken gets a counter, so a backup is **never** overwritten
/// (a new name each time, never an older one).
fn unique_backup_path(path: &Path, stamp: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut candidate = path.with_file_name(format!("{name}{BACKUP_SUFFIX}{stamp}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{name}{BACKUP_SUFFIX}{stamp}-{n}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two double-quote helpers differ in exactly one thing, the `$`.
    #[test]
    fn the_two_double_quote_helpers_differ_only_in_the_dollar() {
        let path = r#"/h/a"b\c`d$HOME"#;
        assert_eq!(quote_for_shell(path), r#""/h/a\"b\\c\`d\$HOME""#);
        assert_eq!(quote_keeping_dollars(path), r#""/h/a\"b\\c\`d$HOME""#);
        assert_eq!(quote_for_shell("plain"), "\"plain\"");
        assert_eq!(quote_keeping_dollars(""), "\"\"");
    }

    #[test]
    fn every_shell_has_a_script_that_emits_the_four_marks() {
        for shell in Shell::ALL {
            let script = shell.script();
            assert!(
                !script.is_empty(),
                "the script of {} is empty",
                shell.name()
            );
            for mark in ["A", "B", "C", "D;"] {
                assert!(
                    script.contains(mark),
                    "the script of {} does not emit the mark {}",
                    shell.name(),
                    mark
                );
            }
        }
    }

    #[test]
    fn the_bash_init_file_reads_the_persons_bashrc_first() {
        let init = BASH_INIT_SCRIPT;
        let bashrc = init.find(".bashrc").expect("the init file reads .bashrc");
        let integration = init
            .find("bash.sh")
            .expect("the init file sources the integration");
        assert!(
            bashrc < integration,
            "the init file must read the person's .bashrc before the integration"
        );
    }

    #[test]
    fn every_shell_is_found_by_its_own_name() {
        for shell in Shell::ALL {
            assert_eq!(Shell::from_name(shell.name()), Some(*shell));
        }
        assert_eq!(Shell::from_name("powershell"), None);
        assert_eq!(Shell::from_name("BASH"), None);
    }

    #[test]
    fn the_files_are_the_three_scripts_the_bash_init_file_and_the_powershell_one() {
        let names: Vec<&str> = files().iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            vec![
                "bash.sh",
                "zsh.sh",
                "fish.sh",
                "bash-init.sh",
                "powershell.ps1"
            ]
        );
    }

    #[test]
    fn the_powershell_script_emits_the_four_marks() {
        let script = POWERSHELL_SCRIPT;
        for mark in ["133;A", "133;B", "133;C", "133;D"] {
            assert!(
                script.contains(mark),
                "the PowerShell script does not emit the mark {mark}"
            );
        }
    }

    #[test]
    fn the_cmd_prompt_carries_the_marks_and_the_persons_own_prompt() {
        let prompt = cmd_prompt_with_marks(Some("$P$G"));
        assert!(
            prompt.contains("$E]133;A$E\\"),
            "the A mark is not in the prompt: {prompt}"
        );
        assert!(
            prompt.contains("$E]133;B$E\\"),
            "the B mark is not in the prompt: {prompt}"
        );
        assert!(
            prompt.contains("$E]7;file:///$P$E\\"),
            "the working directory is not in the prompt: {prompt}"
        );
        assert!(
            prompt.contains("$P$G"),
            "the person's own prompt is not in the prompt: {prompt}"
        );
        // The default prompt of `cmd.exe` is used when the person has none.
        let default = cmd_prompt_with_marks(None);
        assert!(
            default.contains("$P$G"),
            "the default prompt of cmd.exe is not in the prompt: {default}"
        );
    }

    #[test]
    fn the_windows_shells_are_found_by_their_own_names() {
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new("powershell.exe")),
            Some(Integration::PowerShell)
        );
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new("pwsh.exe")),
            Some(Integration::PowerShell)
        );
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new("cmd.exe")),
            Some(Integration::Cmd)
        );
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new(r"C:\Windows\System32\cmd.exe")),
            Some(Integration::Cmd)
        );
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new("bash")),
            Some(Integration::Posix(Shell::Bash))
        );
        assert_eq!(
            Integration::of_program(std::ffi::OsStr::new("nu.exe")),
            None
        );
    }

    #[test]
    fn the_init_files_are_the_login_file_and_the_zsh_rc() {
        let names: Vec<&str> = init_files().iter().map(|(name, _)| *name).collect();
        assert_eq!(names, vec!["bash-login.sh", ".zshrc"]);
    }

    #[test]
    fn the_login_file_reads_the_profile_before_the_integration() {
        let init = BASH_LOGIN_SCRIPT;
        let profile = init
            .find(".bash_profile")
            .expect("the login file reads a profile");
        let integration = init
            .find("bash.sh")
            .expect("the login file sources the integration");
        assert!(
            profile < integration,
            "the profile must be read before the integration"
        );
    }

    #[test]
    fn the_zsh_rc_reads_the_persons_files_before_the_integration() {
        let rc = ZSH_RC_SCRIPT;
        let own = rc
            .find(".zshrc")
            .expect("the rc file reads the person's .zshrc");
        let integration = rc
            .find("zsh.sh")
            .expect("the rc file sources the integration");
        assert!(
            own < integration,
            "the person's own file must be read before the integration"
        );
    }
}
