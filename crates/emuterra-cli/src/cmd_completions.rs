//! `emt completions` and `emt shim`.
//!
//! ## Why the generator is hand-written
//!
//! `clap_complete` is **not** in `Cargo.lock` and not in the local registry
//! cache, and every gate of this repository is **local**: a package that has to
//! be fetched from the network is a gate that cannot run offline.
//!
//! **No package enters `Cargo.lock`** and the closure does not move: the
//! default build stays at **51** and the shipped one at **239** — the numbers
//! `crates/emuterra-cli/tests/budget.rs` measures on both sides.
//!
//! ## The tree is the one `--help` prints
//!
//! The generator walks **the same `clap` tree** the parser builds: the binary
//! hands it over (`Cli::command()`), so a command that is not in the tree cannot
//! be in a completion script, and a command that is in the tree is in **every**
//! script.
//!
//! Every script carries a **manifest** — one comment line per command, with the
//! path to it (`bookmark preset save`) — so the script says what it completes
//! and a test can read the list back out of it. The manifest is a comment in
//! all four shells, and it is the *tree* that is written down, not a copy of
//! it: the test compares it with the commands the **binary's own `--help`**
//! lists, which is the independent side of the claim.
//!
//! ## The shim prints and writes nothing
//!
//! `emt shim bash` prints an `ssh` wrapper and **edits nothing** — the
//! person decides where it goes. The PowerShell wrapper is a **`function`** and
//! not an alias, because `Set-Alias` does not pass the arguments through.

use crate::{Ctx, EXIT_CONFIG, EXIT_OK};
use clap::{Command, ValueEnum};

/// The shells this build writes a completion script or a shim for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Shell {
    /// `bash` — the script is `eval`ed into the running shell.
    #[value(name = "bash")]
    Bash,
    /// `zsh` — the script carries the `#compdef` line.
    #[value(name = "zsh")]
    Zsh,
    /// `fish` — the script is a list of `complete` lines.
    #[value(name = "fish")]
    Fish,
    /// PowerShell — the script registers an argument completer.
    ///
    /// The word is **`powershell`** and not `power-shell`: the name of the
    /// shell is the name a person types, and `clap`'s own spelling of the
    /// variant (`PowerShell` → `power-shell`) is not it.
    #[value(name = "powershell")]
    PowerShell,
}

impl Shell {
    /// The word the person types.
    pub fn word(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::PowerShell => "powershell",
        }
    }
}

/// One command of the tree, with the commands under it.
#[derive(Clone, Debug)]
pub struct CommandEntry {
    /// The command's name — the word the person types.
    pub name: String,
    /// The one-line description `--help` prints beside it.
    pub about: String,
    /// The commands under this one.
    pub children: Vec<CommandEntry>,
}

/// The commands of the tree, with the commands under each.
///
/// The tree is the **`clap` one** — the same object the parser builds — so the
/// completions and `--help` cannot disagree.
///
/// **`clap`'s own `help` command is left out**, and so is the mirror of the
/// tree under it: `clap`'s `help` subcommand has a child for every command of
/// its parent (`emt help bookmark add` prints the help of
/// `bookmark add`), so completing it would offer a path nobody types. The
/// shell's own `?` and the program's `--help` cover it.
pub fn entries(command: &Command) -> Vec<CommandEntry> {
    children(command)
}

fn children(command: &Command) -> Vec<CommandEntry> {
    command
        .get_subcommands()
        .filter(|sub| sub.get_name() != "help")
        .map(entry)
        .collect()
}

fn entry(command: &Command) -> CommandEntry {
    CommandEntry {
        name: command.get_name().to_string(),
        about: command
            .get_about()
            .map(|about| about.to_string())
            .unwrap_or_default(),
        children: children(command),
    }
}

/// The long options of the root command — the flags a person may type
/// anywhere.
///
/// They come out of the **tree** as well, so a new global option is completed
/// without a second list to keep in step.
fn long_flags(command: &Command) -> Vec<String> {
    let mut flags: Vec<String> = Vec::new();
    for arg in command.get_arguments() {
        let Some(long) = arg.get_long() else {
            continue;
        };
        let flag = format!("--{long}");
        if !flags.contains(&flag) {
            flags.push(flag);
        }
    }
    flags
}

/// The completion script for a shell.
///
/// The **pure** half: it takes the tree and returns the text, so a test can
/// read the bytes without a process.
pub fn script(shell: Shell, command: &Command) -> String {
    let tree = entries(command);
    let flags = long_flags(command);
    match shell {
        Shell::Bash => bash(&tree, &flags),
        Shell::Zsh => zsh(&tree, &flags),
        Shell::Fish => fish(&tree, &flags),
        Shell::PowerShell => powershell(&tree, &flags),
    }
}

/// `emt completions <shell>` — the script, on **stdout**.
///
/// The script is **data**: it is what the person evaluates, and `--json`
/// does not apply to it.
pub fn completions(ctx: &Ctx, shell: Shell, command: &Command) -> u8 {
    let settings = match ctx.settings_lenient() {
        Ok(settings) => settings,
        Err(e) => return crate::settings_fault(&e),
    };
    if !settings.bool_or_default("cli.completions") {
        eprintln!("✗ {}", crate::i18n::t("cmd.completions.off"));
        eprintln!("  {}", crate::i18n::t("cmd.completions.turn-on"));
        eprintln!("  {}", crate::i18n::t("cmd.completions.turn-on-how"));
        return EXIT_CONFIG;
    }
    print!("{}", script(shell, command));
    EXIT_OK
}

/// The `ssh` wrapper — the text a person puts in their own profile.
///
/// **Printed, never written**: the program does not touch a file of the
/// person's without being asked.
pub fn shim_script(shell: Shell) -> String {
    match shell {
        Shell::Bash | Shell::Zsh => "# Emuterra's `ssh` wrapper for the shell.\n\
             #\n\
             # Put this in your rc file (`~/.bashrc`, `~/.zshrc`), or load it with:\n\
             #   eval \"$(emt shim bash)\"\n\
             #\n\
             # It makes `ssh` open the session through Emuterra, which reads the same\n\
             # ~/.ssh/config and applies the same trust rules — a changed host key is\n\
             # still a question, and the saved password is still the saved one.\n\
             \n\
             ssh() { emt ssh \"$@\"; }\n"
            .to_string(),
        Shell::Fish => "# Emuterra's `ssh` wrapper for fish.\n\
             #\n\
             # Put this in `~/.config/fish/config.fish`, or load it with:\n\
             #   emt shim fish | source\n\
             #\n\
             # It makes `ssh` open the session through Emuterra, which reads the same\n\
             # ~/.ssh/config and applies the same trust rules.\n\
             \n\
             function ssh\n\
             \x20   emt ssh $argv\n\
             end\n"
            .to_string(),
        Shell::PowerShell => "# Emuterra's `ssh` wrapper for PowerShell.\n\
             #\n\
             # Put this in your `$PROFILE`, or load it with:\n\
             #   emt shim powershell | Out-String | Invoke-Expression\n\
             #\n\
             # It is a **function** and not an alias: PowerShell's alias cmdlet\n\
             # does not pass the arguments through, so\n\
             # `ssh -p 2222 host` would lose the port.\n\
             \n\
             function ssh { emt ssh @args }\n"
            .to_string(),
    }
}

/// `emt shim <shell>` — the wrapper, on **stdout**, and nothing else.
///
/// The command **writes nothing**: the person's rc file is theirs, and the
/// program asks before it touches a file of theirs.
pub fn shim(shell: Shell) -> u8 {
    print!("{}", shim_script(shell));
    EXIT_OK
}

// ── the four scripts ────────────────────────────────────────────────────────

/// The manifest: one comment line per command, with the path to it.
///
/// It is the **appendix** of the script — the part that says what the script
/// completes — and it is a comment in all four shells, so it costs the shell
/// nothing. A test reads it back and compares it with the commands the
/// program's own `--help` lists: the two come from different places, so a
/// generator that forgot a command is caught.
fn manifest(entries: &[CommandEntry], prefix: &str, out: &mut String) {
    if prefix.is_empty() {
        out.push_str(
            "\n# The commands this script completes — one per line, with the path to it.\n",
        );
    }
    for entry in entries {
        let path = if prefix.is_empty() {
            entry.name.clone()
        } else {
            format!("{prefix} {}", entry.name)
        };
        out.push_str("# emt-command: ");
        out.push_str(&path);
        out.push('\n');
        manifest(&entry.children, &path, out);
    }
}

/// The commands under every command of the tree, merged by the parent's name.
///
/// The **merge** is what makes the four scripts simple: two commands with the
/// same name (`ls` under `bookmark` and under `folder`) are one list, and a
/// name that appears twice is written once.
fn groups(entries: &[CommandEntry]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for entry in entries {
        collect_groups(entry, &mut out);
    }
    out
}

fn collect_groups(entry: &CommandEntry, out: &mut Vec<(String, Vec<String>)>) {
    if entry.children.is_empty() {
        return;
    }
    let names: Vec<String> = entry.children.iter().map(|c| c.name.clone()).collect();
    match out.iter_mut().find(|(parent, _)| *parent == entry.name) {
        Some((_, existing)) => {
            for name in names {
                if !existing.contains(&name) {
                    existing.push(name);
                }
            }
        }
        None => out.push((entry.name.clone(), names)),
    }
    for child in &entry.children {
        collect_groups(child, out);
    }
}

fn names(entries: &[CommandEntry]) -> Vec<String> {
    entries.iter().map(|entry| entry.name.clone()).collect()
}

fn words(items: &[String]) -> String {
    items.join(" ")
}

fn bash(entries: &[CommandEntry], flags: &[String]) -> String {
    let mut out = String::new();
    out.push_str("# emt completions for bash.\n");
    out.push_str("# Generated by `emt completions bash` — regenerate it; do not edit it.\n");
    out.push_str(
        "#\n# Load it into the running shell with:\n#   eval \"$(emt completions bash)\"\n",
    );
    out.push('\n');
    out.push_str("_emt_completions() {\n");
    out.push_str("    local cur prev\n");
    out.push_str("    COMPREPLY=()\n");
    out.push_str("    cur=\"${COMP_WORDS[COMP_CWORD]}\"\n");
    out.push_str("    prev=\"${COMP_WORDS[COMP_CWORD-1]}\"\n");
    out.push('\n');
    out.push_str("    case \"${prev}\" in\n");
    out.push_str("        emt)\n");
    out.push_str(&format!(
        "            COMPREPLY=( $(compgen -W \"{}\" -- \"${{cur}}\") )\n",
        words(&names(entries))
    ));
    out.push_str("            return 0\n            ;;\n");
    for (parent, children) in groups(entries) {
        out.push_str(&format!("        {parent})\n"));
        out.push_str(&format!(
            "            COMPREPLY=( $(compgen -W \"{}\" -- \"${{cur}}\") )\n",
            words(&children)
        ));
        out.push_str("            return 0\n            ;;\n");
    }
    out.push_str("    esac\n\n");
    out.push_str("    if [[ \"${cur}\" == -* ]]; then\n");
    out.push_str(&format!(
        "        COMPREPLY=( $(compgen -W \"{}\" -- \"${{cur}}\") )\n",
        words(flags)
    ));
    out.push_str("    fi\n");
    out.push_str("    return 0\n}\n\n");
    out.push_str("complete -F _emt_completions emt\n");
    manifest(entries, "", &mut out);
    out
}

fn zsh(entries: &[CommandEntry], flags: &[String]) -> String {
    let mut out = String::new();
    out.push_str("#compdef emt\n");
    out.push_str("# emt completions for zsh.\n");
    out.push_str("# Generated by `emt completions zsh` — regenerate it; do not edit it.\n");
    out.push_str(
        "#\n# Load it into the running shell with:\n#   eval \"$(emt completions zsh)\"\n\
         # (the shell must have run `autoload -U compinit && compinit` first)\n",
    );
    out.push('\n');
    out.push_str("_emt_completions() {\n");
    out.push_str("    local -a commands\n");
    out.push_str("    commands=(\n");
    for entry in entries {
        out.push_str(&format!(
            "        '{}:{}'\n",
            entry.name,
            zsh_text(&entry.about)
        ));
    }
    out.push_str("    )\n\n");
    out.push_str("    if (( CURRENT == 2 )); then\n");
    out.push_str("        _describe -t commands 'emt command' commands\n");
    out.push_str("        return 0\n");
    out.push_str("    fi\n\n");
    out.push_str("    case \"${words[2]}\" in\n");
    for (parent, children) in groups(entries) {
        out.push_str(&format!("        {parent})\n"));
        out.push_str("            local -a subcommands\n");
        out.push_str("            subcommands=(\n");
        for child in children {
            out.push_str(&format!("                '{child}'\n"));
        }
        out.push_str("            )\n");
        out.push_str(&format!(
            "            _describe -t commands 'emt {parent} command' subcommands\n"
        ));
        out.push_str("            return 0\n            ;;\n");
    }
    out.push_str("    esac\n\n");
    out.push_str("    _arguments \\\n");
    for flag in flags {
        out.push_str(&format!("        '{flag}' \\\n"));
    }
    out.push_str("        '*:file:_files'\n");
    out.push_str("}\n\n");
    out.push_str("if (( $+functions[compdef] )); then\n");
    out.push_str("    compdef _emt_completions emt\n");
    out.push_str("fi\n");
    manifest(entries, "", &mut out);
    out
}

fn fish(entries: &[CommandEntry], flags: &[String]) -> String {
    let mut out = String::new();
    out.push_str("# emt completions for fish.\n");
    out.push_str("# Generated by `emt completions fish` — regenerate it; do not edit it.\n");
    out.push_str("#\n# Load it into the running shell with:\n#   emt completions fish | source\n");
    out.push('\n');
    out.push_str("complete -c emt -f\n");
    for entry in entries {
        out.push_str(&format!(
            "complete -c emt -n '__fish_use_subcommand' -a '{}' -d '{}'\n",
            entry.name,
            fish_text(&entry.about)
        ));
    }
    for (parent, children) in groups(entries) {
        for child in children {
            out.push_str(&format!(
                "complete -c emt -n '__fish_seen_subcommand_from {parent}' -a '{child}'\n"
            ));
        }
    }
    for flag in flags {
        let long = flag.trim_start_matches("--");
        out.push_str(&format!("complete -c emt -l '{long}'\n"));
    }
    manifest(entries, "", &mut out);
    out
}

fn powershell(entries: &[CommandEntry], flags: &[String]) -> String {
    let mut out = String::new();
    out.push_str("# emt completions for PowerShell.\n");
    out.push_str("# Generated by `emt completions powershell` — regenerate it.\n");
    out.push_str(
        "#\n# Load it into the running shell with:\n\
         #   emt completions powershell | Out-String | Invoke-Expression\n",
    );
    out.push('\n');
    out.push_str("Register-ArgumentCompleter -Native -CommandName 'emt' -ScriptBlock {\n");
    out.push_str("    param($wordToComplete, $commandAst, $cursorPosition)\n\n");
    out.push_str(&format!(
        "    $commands = @({})\n",
        powershell_list(&names(entries))
    ));
    out.push_str("    $subcommands = @()\n");
    out.push_str("    if ($commandAst.CommandElements.Count -gt 2) {\n");
    out.push_str("        $previous = $commandAst.CommandElements[$commandAst.CommandElements.Count - 2].Value\n");
    out.push_str("        switch ($previous) {\n");
    for (parent, children) in groups(entries) {
        out.push_str(&format!(
            "            '{parent}' {{ $subcommands = @({}) }}\n",
            powershell_list(&children)
        ));
    }
    out.push_str("        }\n");
    out.push_str("    }\n\n");
    out.push_str(
        "    $candidates = if ($subcommands.Count -gt 0) { $subcommands } else { $commands }\n",
    );
    out.push_str("    $candidates |\n");
    out.push_str("        Where-Object { $_ -like \"$wordToComplete*\" } |\n");
    out.push_str("        ForEach-Object {\n");
    out.push_str(
        "            [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)\n",
    );
    out.push_str("        }\n");
    out.push_str("}\n");
    out.push('\n');
    out.push_str(&format!("$emtOptions = @({})\n", powershell_list(flags)));
    manifest(entries, "", &mut out);
    out
}

// ── the text that goes into a shell ─────────────────────────────────────────

/// The description in **one line**: the control characters (and the escape
/// sequences) are dropped and the spaces are collapsed.
///
/// A description that spans two lines would break every one of the four
/// scripts, and an escape sequence in it would put colour into a completion
/// menu.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut escape = false;
    for ch in text.chars() {
        if escape {
            if ch.is_ascii_alphabetic() {
                escape = false;
            }
            continue;
        }
        if ch == '\u{1b}' {
            escape = true;
            continue;
        }
        if ch.is_control() || ch.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(ch);
    }
    out
}

/// The description for **zsh**: `name:description`, and a `:` or a `'` in the
/// description would end the entry.
fn zsh_text(text: &str) -> String {
    one_line(text).replace(':', " -").replace('\'', "\"")
}

/// The description for **fish**: a single-quoted argument.
fn fish_text(text: &str) -> String {
    one_line(text).replace('\\', "\\\\").replace('\'', "\\'")
}

/// The description for **PowerShell**: a single-quoted argument, where a quote
/// inside is doubled.
fn powershell_text(text: &str) -> String {
    one_line(text).replace('\'', "''")
}

/// The names as a PowerShell array.
fn powershell_list(items: &[String]) -> String {
    items
        .iter()
        .map(|item| format!("'{}'", powershell_text(item)))
        .collect::<Vec<String>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny tree, so the generators are asked about a shape the product does
    /// not have to be asked about.
    fn tree() -> Command {
        Command::new("emt")
            .subcommand(
                Command::new("hosts")
                    .about("List the hosts from the ssh config")
                    .subcommand(Command::new("ls").about("List them")),
            )
            .subcommand(Command::new("bookmark").about("Bookmarks"))
    }

    #[test]
    fn every_command_is_in_the_manifest_of_every_script() {
        let command = tree();
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell] {
            let script = script(shell, &command);
            for path in [
                "# emt-command: hosts",
                "# emt-command: hosts ls",
                "# emt-command: bookmark",
            ] {
                assert!(
                    script.contains(path),
                    "the {} script has no `{path}`:\n{script}",
                    shell.word()
                );
            }
        }
    }

    #[test]
    fn the_shim_is_a_function_in_every_shell() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell] {
            let script = shim_script(shell);
            assert!(
                script.contains("emt ssh"),
                "the {} shim does not call `emt ssh`: {script}",
                shell.word()
            );
        }
        assert!(
            shim_script(Shell::PowerShell).contains("function ssh"),
            "the PowerShell shim must be a function"
        );
        assert!(
            !shim_script(Shell::PowerShell).contains("Set-Alias"),
            "`Set-Alias` does not pass the arguments through (R25)"
        );
    }

    #[test]
    fn a_description_that_spans_two_lines_becomes_one() {
        assert_eq!(one_line("first\nsecond"), "first second");
        assert_eq!(one_line("  spaced   out  "), "spaced out");
    }
}
