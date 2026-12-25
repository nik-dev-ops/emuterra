//! The installer's **pure** half — the plans and the diff, as tests.
//!
//! The end-to-end half (the backup, the mode, the two refusals) is in the
//! CLI's own test file, because that is where the command is; this file is
//! about the **functions** the window and the shell both call, so a rule
//! that lives here cannot be one answer in the window and another in the
//! shell.

use emuterra_session::shell_integration::{
    self, install_block, plan_install, plan_uninstall, rc_file, remote_block, unified_diff,
    unified_diff_named, Shell, BLOCK_BEGIN, BLOCK_END,
};
use std::path::{Path, PathBuf};

#[test]
fn the_rc_file_is_the_shells_own() {
    let home = Path::new("/home/web-1");
    assert_eq!(rc_file(Shell::Bash, home), Path::new("/home/web-1/.bashrc"));
    assert_eq!(rc_file(Shell::Zsh, home), Path::new("/home/web-1/.zshrc"));
    assert_eq!(
        rc_file(Shell::Fish, home),
        Path::new("/home/web-1/.config/fish/config.fish")
    );
}

/// fish reads `$XDG_CONFIG_HOME/fish/config.fish` when that variable is set
/// and `~/.config/fish/config.fish` only when it is not — so the rc file
/// depends on the environment, and the installer has to write the one the
/// shell reads.
#[test]
fn the_rc_file_of_fish_follows_the_xdg_directory() {
    let home = Path::new("/home/web-1");
    let xdg = Path::new("/home/web-1/xdg");
    assert_eq!(
        shell_integration::rc_file_with(Shell::Fish, home, Some(xdg)),
        Path::new("/home/web-1/xdg/fish/config.fish")
    );
    assert_eq!(
        shell_integration::rc_file_with(Shell::Fish, home, None),
        Path::new("/home/web-1/.config/fish/config.fish")
    );
    // bash and zsh read out of the home and nowhere else.
    assert_eq!(
        shell_integration::rc_file_with(Shell::Bash, home, Some(xdg)),
        Path::new("/home/web-1/.bashrc")
    );
}

/// The path is put into the shell line **quoted**: a home may hold a `"`, a
/// `$` or a `\`, and an unquoted path either breaks the rc file or expands.
#[test]
fn the_block_survives_a_home_with_a_quote_a_dollar_and_a_backslash() {
    let script = Path::new("/tmp/we\"ird/$home/back\\slash/bash.sh");
    let block = install_block(Shell::Bash, script);

    assert!(
        block.contains(r#"\""#),
        "the double quote is escaped: {block}"
    );
    assert!(
        block.contains(r"\$home"),
        "the dollar is escaped, so the path does not expand: {block}"
    );
    assert!(
        block.contains(r"back\\slash"),
        "the backslash is escaped: {block}"
    );

    // And the rc file the block makes **parses**: a file that does not parse
    // is a shell that prints a syntax error on every start.
    //
    // The block goes to the shell on **standard input** and not in a file named
    // on the command line: the claim is about the block's *text*, and the text
    // is the same on both platforms — so the text is what the shell is given.
    let shell = match posix_shell() {
        Ok(shell) => shell,
        Err(reason) => {
            println!("skipped: {reason}");
            return;
        }
    };
    // The tripwire for the red: the shell this check runs is a **native**
    // program and not the WSL launcher. The launcher lives in the Windows
    // system directory, and it is the one program on a Windows `PATH` that a
    // busy machine cannot be relied on to answer.
    #[cfg(windows)]
    {
        if let Some(system) = std::env::var_os("SystemRoot").filter(|s| !s.is_empty()) {
            assert!(
                !shell.starts_with(&system),
                "the parse check must not run the WSL launcher: {}",
                shell.display()
            );
        }
    }
    let output = std::process::Command::new(&shell)
        .arg("-n")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write as _;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(block.as_bytes())?;
                // The handle is dropped here: the shell sees the end of its input.
            }
            child.wait_with_output()
        });
    match output {
        Ok(out) => assert!(
            out.status.success(),
            "the rc file parses: {} said: {}",
            shell.display(),
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(e) => println!("skipped: the shell cannot be run here: {e}"),
    }
}

// ## The shell that parses the block, and why it is looked for
//
// On Unix `bash` is bash. On Windows `bash` is the **WSL launcher**
// (`C:\Windows\System32\bash.exe`): a real bash, but in another operating
// system, reached over the **WSL interop socket** — and that socket is the
// one the Windows test run itself uses. Under the load of eight test
// binaries at once it stalls, and the launcher's `bash -n` then ends with a
// non-zero status and **no message at all**, after a wait of its own: a red
// that says nothing whatever about the block it was checking.
//
// The launcher is also the **wrong** shell on Windows. The block goes into
// the rc file of the person's own bash, and the product resolves a Windows
// home to `%USERPROFILE%` (`emuterra-cli`'s `home_dir`) — that is the
// **Windows profile**, which is the home of Git for Windows' bash. The WSL
// distro has a home of its own, in its own filesystem, and the product never
// writes an rc file there.
//
// So the Windows check runs the bash that **Git for Windows** ships beside
// its own `git.exe`, and it says so when the machine has none: a check that
// did not run says why, and never reaches for the launcher.

/// The POSIX shell that parses the block, or the reason there is none.
#[cfg(unix)]
fn posix_shell() -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("bash");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("bash is not on PATH, so the block is not parsed here".to_string())
}

/// The Windows half of [`posix_shell`]: the bash of **Git for Windows**.
///
/// The shells sit in `bin` and `usr\bin`, beside the `cmd` directory that
/// holds the `git.exe` on `PATH` — the layout of the installation, not a
/// path written down here.
#[cfg(windows)]
fn posix_shell() -> Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        if !dir.join("git.exe").is_file() {
            continue;
        }
        for candidate in [
            dir.join("..").join("bin").join("bash.exe"),
            dir.join("..").join("usr").join("bin").join("bash.exe"),
            dir.join("bash.exe"),
        ] {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(
        "this machine has no native POSIX shell: Git for Windows ships one \
         beside its own git.exe, and the bash on PATH is the WSL launcher"
            .to_string(),
    )
}

/// The **remote** block says that it is for a remote host: it is otherwise
/// the same shape as the local one, and a person who pastes it into their
/// own `~/.bashrc` gets an inert block and no sentence telling them they
/// have the wrong one.
#[test]
fn the_remote_block_says_that_it_is_for_a_remote_host() {
    let block = remote_block(Shell::Bash);
    assert!(
        block.contains("REMOTE"),
        "the block says that it is for a remote host: {block}"
    );
}

#[test]
fn the_block_is_marked_and_mentions_the_script() {
    let block = install_block(
        Shell::Bash,
        Path::new("/etc/emuterra/shell_integration/bash.sh"),
    );
    assert!(block.starts_with(BLOCK_BEGIN), "{block}");
    assert!(block.trim_end().ends_with(BLOCK_END), "{block}");
    assert!(
        block.contains("/etc/emuterra/shell_integration/bash.sh"),
        "the block sources the script: {block}"
    );
    assert!(
        block.contains("emt shell-integration uninstall bash"),
        "the block says how to take it away: {block}"
    );
}

#[test]
fn every_shell_has_a_block_of_its_own() {
    for shell in Shell::ALL {
        let block = install_block(*shell, Path::new("/tmp/script.sh"));
        assert!(block.starts_with(BLOCK_BEGIN), "{shell:?}: {block}");
        assert!(block.trim_end().ends_with(BLOCK_END), "{shell:?}: {block}");
        assert!(
            block.contains(shell.name()),
            "the block names the shell: {shell:?}: {block}"
        );
    }
}

#[test]
fn the_remote_block_names_the_remote_directory() {
    let block = remote_block(Shell::Bash);
    assert!(
        block.contains("$HOME/.emuterra-shell-integration/bash.sh"),
        "the remote block names the place the script goes: {block}"
    );
    assert!(
        !block.contains("\"~/"),
        "the line uses $HOME and not a tilde: a tilde inside quotes is literal: {block}"
    );
    assert!(
        !block.contains("/tmp"),
        "and it names no path of this machine: {block}"
    );
}

#[test]
fn a_second_install_is_a_no_op() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let once = plan_install("export EDITOR=vi\n", &block).expect("the first install");
    assert_eq!(
        plan_install(&once, &block),
        None,
        "the second install changes nothing"
    );
}

#[test]
fn the_install_keeps_the_persons_own_lines_first() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let planned =
        plan_install("export EDITOR=vi\nexport PAGER=less\n", &block).expect("the install");
    assert!(
        planned.starts_with("export EDITOR=vi\nexport PAGER=less\n"),
        "the person's own lines come first: {planned}"
    );
    assert!(
        planned.ends_with(&block),
        "the block is at the end: {planned}"
    );
}

#[test]
fn a_file_without_a_final_newline_gets_one_before_the_block() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let planned = plan_install("export EDITOR=vi", &block).expect("the install");
    assert!(
        planned.starts_with("export EDITOR=vi\n"),
        "the block starts on a line of its own: {planned}"
    );
}

#[test]
fn the_uninstall_removes_exactly_the_block() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let original = "export EDITOR=vi\nexport PAGER=less\n";
    let installed = plan_install(original, &block).expect("the install");
    let back = plan_uninstall(&installed).expect("the uninstall");
    assert_eq!(back, original, "the file is the original, byte for byte");
}

#[test]
fn an_uninstall_of_a_file_without_a_block_is_a_no_op() {
    assert_eq!(plan_uninstall("export EDITOR=vi\n"), None);
    assert_eq!(plan_uninstall(""), None);
}

/// A file that carries the block **twice** is a file the tool can get out
/// of: the uninstall removes **every** block.
#[test]
fn every_block_is_removed() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let text = format!("export A=1\n{block}export B=2\n{block}");
    let back = plan_uninstall(&text).expect("the blocks are there");
    assert_eq!(
        back, "export A=1\nexport B=2\n",
        "both blocks are gone and the person's own lines are left"
    );
}

/// A **begin marker with no end marker** is a file the person cannot get out
/// of with the tool — the install repairs it instead of refusing.
#[test]
fn a_broken_block_is_repaired_by_the_install() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    let text = format!("export EDITOR=vi\n{BLOCK_BEGIN}\nif [ -f \"/x\" ]; then . \"/x\"; fi\n");
    let planned = plan_install(&text, &block).expect("the install repairs it");
    assert_eq!(
        planned.matches(BLOCK_BEGIN).count(),
        1,
        "there is exactly one block: {planned}"
    );
    assert!(planned.contains(BLOCK_END), "and it is closed: {planned}");
    assert!(
        planned.starts_with("export EDITOR=vi\n"),
        "the person's own line survives: {planned}"
    );
}

#[test]
fn a_file_with_a_block_is_recognised() {
    let block = install_block(Shell::Bash, Path::new("/tmp/bash.sh"));
    assert!(shell_integration::has_block(&block));
    assert!(!shell_integration::has_block("export EDITOR=vi\n"));
}

#[test]
fn the_diff_of_two_texts_shows_what_changed() {
    let old = "one\ntwo\nthree\n";
    let new = "one\ntwo\nthree\nfour\n";
    let diff = unified_diff(old, new);
    assert!(diff.starts_with("--- a/rc\n+++ b/rc\n"), "{diff}");
    assert!(diff.contains("+four"), "the added line is there: {diff}");
    assert!(diff.contains(" one"), "the context is there: {diff}");
}

#[test]
fn the_diff_of_the_same_text_is_empty() {
    assert_eq!(unified_diff("one\ntwo\n", "one\ntwo\n"), "");
}

#[test]
fn the_diff_names_the_two_sides() {
    let diff = unified_diff_named("a\n", "b\n", "/home/web-1/.bashrc", "/home/web-1/.bashrc");
    assert!(
        diff.starts_with("--- /home/web-1/.bashrc\n+++ /home/web-1/.bashrc\n"),
        "{diff}"
    );
}

#[test]
fn the_diff_marks_a_line_without_a_newline() {
    let diff = unified_diff("one\ntwo", "one\ntwo\n");
    assert!(
        diff.contains("\\ No newline at end of file"),
        "the marker of GNU's diff is there: {diff}"
    );
}

/// The hunks are grouped the way GNU's `diff -u` groups them: two changes
/// with **six** unchanged lines between them are **one** hunk, and seven
/// unchanged lines are two.
#[test]
fn the_diff_groups_the_hunks_the_way_gnu_does() {
    let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let new = "A\nb\nc\nd\ne\nf\ng\nH\n";
    let diff = unified_diff(old, new);
    assert_eq!(
        hunks(&diff),
        1,
        "six unchanged lines between two changes are one hunk: {diff}"
    );
    assert!(
        diff.contains("@@ -1,8 +1,8 @@"),
        "the hunk is GNU's: {diff}"
    );

    // Seven unchanged lines are two hunks.
    let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\n";
    let new = "A\nb\nc\nd\ne\nf\ng\nh\nI\n";
    let diff = unified_diff(old, new);
    assert_eq!(
        hunks(&diff),
        2,
        "seven unchanged lines between two changes are two hunks: {diff}"
    );
}

/// The number of **hunks** in a diff — the hunk headers, and not the two
/// `@@` of one header.
fn hunks(diff: &str) -> usize {
    diff.lines().filter(|line| line.starts_with("@@ ")).count()
}
