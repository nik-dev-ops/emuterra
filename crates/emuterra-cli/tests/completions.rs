//! `emt completions` and `emt shim` — the integration tests.
//!
//! ## What is proved here
//!
//! * **the completions and `--help` come from the same table** — the
//!   manifest every script carries is compared with the commands the
//!   **binary's own `--help`** lists, and every one of them is completed by
//!   every script. The two sides are independent: the manifest comes out of
//!   the generator, the list comes out of the program that parses the
//!   arguments, and a generator that forgot a command is caught;
//! * **`cli.completions = false` refuses the command** with a sentence, and
//!   nothing is printed;
//! * **`shim` writes nothing** — a temporary `HOME` is listed before and
//!   after, and the two listings are the same;
//! * **the PowerShell shim is a `function`** and not an alias, because
//!   `Set-Alias` does not pass the arguments through.
//!
//! **No test touches the person's own files.** Every one of them names the
//! files it uses, and the `shim` test runs with a `HOME` of its own.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

/// The program, with the **settings of nobody**.
///
/// The program reads the settings of the **person** who runs it, and on
/// Windows there is no environment variable that moves the settings
/// directory — `dirs` asks the shell for `FOLDERID_RoamingAppData` — so a
/// test that drives the real binary reads the **machine's** settings, its
/// language included, and its answer depends on the machine the suite runs
/// on. `--config` names the settings file, and a file that is **not there**
/// is the defaults: the English catalogue the parser below reads.
fn run_isolated(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// The shells the two commands are for.
const SHELLS: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

// ── the program's own command tree ──────────────────────────────────────────

/// The commands the program's `--help` lists, under a heading.
///
/// The list is read out of the **help the program prints**, and not out of a
/// table written here: a table written here is a second copy of the tree, and
/// a copy that is wrong in the same way as the code cannot be caught by
/// anybody reading the diff.
fn command_names(help: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut in_commands = false;
    for line in help.lines() {
        if line.trim_end() == "Commands:" {
            in_commands = true;
            continue;
        }
        if !in_commands {
            continue;
        }
        // The entries are indented by **two** spaces; a description that had
        // to be wrapped is indented deeper, and it is **not** a command.
        if !line.starts_with("  ") || line.starts_with("   ") {
            break;
        }
        let Some(name) = line.split_whitespace().next() else {
            break;
        };
        if !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            break;
        }
        names.push(name.to_string());
    }
    names
}

/// Every command of the program, with the path to it (`bookmark preset save`).
///
/// The walk goes as deep as the commands go: `bookmark` has `preset`, and
/// `preset` has four commands of its own.
fn program_commands() -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let root = run_isolated(&["--help"]);
    assert_eq!(code(&root), 0, "`--help` must exit 0: {}", stderr(&root));
    let names = command_names(&stdout(&root));
    assert!(
        names.iter().any(|n| n == "hosts") && names.iter().any(|n| n == "version"),
        "the help of the program lists no commands at all — the parser of the help is \
         broken and every claim below would be vacuous: {names:?}"
    );
    for name in names {
        walk(&[name], &mut paths);
    }
    paths.sort();
    paths.dedup();
    paths
}

fn walk(path: &[String], paths: &mut Vec<String>) {
    let joined = path.join(" ");
    // `clap`'s own `help` command is in the tree and in the help, and it has
    // no commands of its own — but asking it for its help prints the **root**
    // help, which would walk the tree again for ever.
    if path.last().map(String::as_str) == Some("help") {
        return;
    }
    paths.push(joined.clone());
    let mut args = path.to_vec();
    args.push("--help".to_string());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run_isolated(&refs);
    if code(&out) != 0 {
        // A command that cannot print its help is not a command of this
        // program, and the walk stops there.
        return;
    }
    for child in command_names(&stdout(&out)) {
        let mut next = path.to_vec();
        next.push(child);
        walk(&next, paths);
    }
}

/// The manifest a script carries: the commands it says it completes.
fn manifest(script: &str) -> BTreeSet<String> {
    script
        .lines()
        .filter_map(|line| line.strip_prefix("# emt-command: "))
        .map(|path| path.trim().to_string())
        .collect()
}

/// The script without its comment lines — the part that does the completing.
fn body(script: &str) -> String {
    script
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<&str>>()
        .join("\n")
}

/// Whether the text holds the word — as a **whole word**.
///
/// A substring is not a word: `key` is inside `keybinds`, and a completion
/// script that answered `keybinds` for a `key` would be a script that offers
/// the wrong command.
fn contains_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() {
        return false;
    }
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    let mut i = 0usize;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before = i == 0 || !is_word(bytes[i - 1]);
            let after = i + needle.len() == bytes.len() || !is_word(bytes[i + needle.len()]);
            if before && after {
                return true;
            }
        }
        i += 1;
    }
    false
}

// ── the claims ─────────────────────────────────────────────────────────────

/// Every command of the program is in **every** completion script.
///
/// The claim is made twice, and the two halves are independent:
///
/// * the **manifest** of the script is the program's own list of commands —
///   the two sides come from different places (the generator and the parser),
///   so a generator that forgot a command is caught;
/// * every **name** of every command is completed by the **body** of the
///   script — the manifest is a comment, and a comment is not a completion.
#[test]
fn every_command_is_in_every_completion_script() {
    let program = program_commands();
    assert!(
        program.len() > 20,
        "the program has only {} commands — the walk is not walking: {program:?}",
        program.len()
    );
    for shell in SHELLS {
        let out = run(&["completions", shell]);
        assert_eq!(
            code(&out),
            0,
            "`completions {shell}` failed: {}",
            stderr(&out)
        );
        let script = stdout(&out);

        // 1. The manifest is the program's own list.
        let mut said: BTreeSet<String> = manifest(&script);
        // `clap`'s own `help` command is in both, and it is left out of the
        // comparison on **both** sides: it is the one command the walk does
        // not ask about, because asking it prints the root help, and `clap`'s
        // `help` has a child for every command of its parent.
        said.retain(|path| !path.split(' ').any(|part| part == "help"));
        let mut expected: BTreeSet<String> = program.iter().cloned().collect();
        expected.retain(|path| !path.split(' ').any(|part| part == "help"));
        assert_eq!(
            said, expected,
            "the {shell} script does not complete the commands of the program"
        );

        // 2. The body completes every one of them.
        let body = body(&script);
        for path in &expected {
            for name in path.split(' ') {
                assert!(
                    contains_word(&body, name),
                    "the {shell} script does not complete `{name}` (of `{path}`)"
                );
            }
        }
    }
}

/// The settings decide whether the command answers at all.
#[test]
fn completions_respect_the_setting() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "cli.completions = false\n").expect("the settings are written");

    let out = run(&[
        "--config",
        &settings.display().to_string(),
        "completions",
        "bash",
    ]);
    assert_ne!(
        code(&out),
        0,
        "the completions were printed although the settings turned them off"
    );
    assert!(
        stdout(&out).is_empty(),
        "nothing is printed when the completions are off: {}",
        stdout(&out)
    );
    let message = stderr(&out);
    assert!(
        message.contains("cli.completions"),
        "the refusal names the key that turned them off: {message}"
    );

    // And with the setting on, the command answers.
    let on_settings = dir.path().join("settings-on.toml");
    std::fs::write(&on_settings, "cli.completions = true\n").expect("the settings are written");
    let on = run(&[
        "--config",
        &on_settings.display().to_string(),
        "completions",
        "bash",
    ]);
    assert_eq!(code(&on), 0, "the build with the setting on answers");
    assert!(stdout(&on).contains("complete -F"));
}

/// The shim **writes nothing**.
///
/// The person's rc file is theirs: the command prints a wrapper and the
/// person decides where it goes.
#[test]
fn shim_writes_no_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("the home is made");
    let before = listing(&home);

    let out = cli()
        .args(["shim", "bash"])
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&out), 0, "`shim bash` failed: {}", stderr(&out));
    assert!(
        stdout(&out).contains("emt ssh"),
        "the shim is printed: {}",
        stdout(&out)
    );

    let after = listing(&home);
    assert_eq!(
        before, after,
        "the shim wrote something into the person's home directory"
    );
}

/// The PowerShell shim is a **`function`** and not an alias.
///
/// `Set-Alias` does not pass the arguments through, so `ssh -p 2222 host`
/// would lose the port.
#[test]
fn the_powershell_shim_is_a_function() {
    let out = run(&["shim", "powershell"]);
    assert_eq!(code(&out), 0, "`shim powershell` failed: {}", stderr(&out));
    let script = stdout(&out);
    assert!(
        script.contains("function ssh"),
        "the PowerShell shim is a function: {script}"
    );
    assert!(
        !script.contains("Set-Alias"),
        "the PowerShell shim must not be an alias: {script}"
    );
}

/// Every shell's shim calls `emt ssh` — the wrapper is the same thing in
/// all four, only the spelling differs.
#[test]
fn every_shim_is_the_ssh_wrapper() {
    for shell in SHELLS {
        let out = run(&["shim", shell]);
        assert_eq!(code(&out), 0, "`shim {shell}` failed: {}", stderr(&out));
        let script = stdout(&out);
        assert!(
            script.contains("emt ssh"),
            "the {shell} shim does not call `emt ssh`: {script}"
        );
    }
}

// ── helpers ────────────────────────────────────────────────────────────────

/// Every path under a directory, sorted.
fn listing(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    collect(root, &mut out);
    out.sort();
    out
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else {
            out.push(path);
        }
    }
}
