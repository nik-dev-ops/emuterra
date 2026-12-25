//! The **command line's own sentences**.
//!
//! The command line speaks the catalogue's language: the help, the faults and
//! the notes come from `assets/i18n/<language>.ftl`, and the language is the
//! one `ui.language` names — the same decision the window makes.
//!
//! The tests here are the three claims of the task:
//!
//! 1. the **locale** decides — the help is Serbian when the settings say so;
//! 2. **no row is an orphan** — every command of the tree has a row in **both**
//!    catalogues, and every key the code names is in both;
//! 3. the **English** did not change — the English help says what the
//!    catalogue says, so the catalogue is the one place the text lives.

use std::path::{Path, PathBuf};
use std::process::Output;

use emuterra_session::i18n::builtin;

/// The settings file that names the language, and the directory it lives in.
fn settings(language: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, format!("ui.language = \"{language}\"\n"))
        .expect("the settings are written");
    (dir, path)
}

/// The program, with the settings file that names the language.
fn run(settings: &Path, args: &[&str]) -> Output {
    crate::test_profile::cli()
        .args(args)
        .arg("--config")
        .arg(settings)
        .env("NO_COLOR", "1")
        .env_remove("LANG")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .output()
        .expect("emuterra starts")
}

/// The **command tree**, read out of the completion script's manifest.
///
/// The manifest is the product's own list of the commands (one comment line
/// per command, with the path to it), so the test walks the tree the program
/// has and not a copy of it.
fn command_paths() -> Vec<String> {
    let output = crate::test_profile::cli()
        .args(["completions", "bash"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    let script = String::from_utf8_lossy(&output.stdout);
    let mut paths = Vec::new();
    for line in script.lines() {
        if let Some(path) = line.strip_prefix("# emt-command: ") {
            paths.push(path.trim().to_string());
        }
    }
    assert!(paths.len() > 50, "the manifest is short: {paths:?}");
    paths
}

/// The catalogue's row of a key, in the language the catalogue is. The
/// built-in catalogue of a language — **taken once**.
///
/// `emuterra_session::i18n::builtin` hands the catalogue out **by value**, and
/// the catalogue is a map of 4 156 rows. The test asks for a row per key and
/// there are hundreds of keys, so the catalogue was copied hundreds of times
/// for one answer. The language's catalogue is copied **once** here.
fn catalogue(language: &str) -> Option<&'static emuterra_session::i18n::Catalogue> {
    static EN: std::sync::OnceLock<Option<emuterra_session::i18n::Catalogue>> =
        std::sync::OnceLock::new();
    static SR_LATN: std::sync::OnceLock<Option<emuterra_session::i18n::Catalogue>> =
        std::sync::OnceLock::new();
    let slot = match language {
        "en" => &EN,
        "sr-Latn" => &SR_LATN,
        _ => return None,
    };
    slot.get_or_init(|| builtin(language)).as_ref()
}

fn row(language: &str, key: &str) -> Option<String> {
    catalogue(language).and_then(|catalogue| catalogue.get(key).map(|value| value.to_string()))
}

/// The catalogue's key of a command — the path with the spaces as dots.
fn key_of(command: &str) -> String {
    format!("command.{}.about", command.replace(' ', "."))
}

/// The **arguments** of a command — the manifest's path, split.
fn arguments_of(command: &str) -> Vec<&str> {
    command.split(' ').collect()
}

#[test]
fn the_settings_name_the_language_of_the_help() {
    let (dir, path) = settings("sr-Latn");
    let output = run(&path, &["--help"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("Prikaži hostove iz ssh konfiguracije"),
        "the help is not in Serbian: {text}"
    );
    assert!(
        !text.contains("List the hosts from the ssh config"),
        "the English sentence is still there: {text}"
    );
    drop(dir);
}

#[test]
fn the_environment_decides_when_the_setting_says_auto() {
    let (dir, path) = settings("auto");
    let output = crate::test_profile::cli()
        .args(["--help"])
        .arg("--config")
        .arg(&path)
        .env("NO_COLOR", "1")
        .env("LANG", "sr_RS.UTF-8")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .output()
        .expect("emuterra starts");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("Prikaži hostove iz ssh konfiguracije"),
        "the environment did not decide the language: {text}"
    );
    drop(dir);
}

#[test]
fn every_command_of_the_tree_has_a_row_in_both_catalogues() {
    for path in command_paths() {
        let key = key_of(&path);
        assert!(
            row("en", &key).is_some(),
            "the English catalogue has no row for `{key}`"
        );
        assert!(
            row("sr-Latn", &key).is_some(),
            "the Serbian catalogue has no row for `{key}`"
        );
    }
}

#[test]
fn every_key_the_code_names_is_in_both_catalogues() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&source, &mut files);
    assert!(!files.is_empty(), "the scan found no source file at all");
    let mut keys = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("the source is readable");
        // The **code** only: a sentence in a comment is prose, and prose that
        // names a key is not a use of it.
        let code: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut rest = code.as_str();
        while let Some(at) = rest.find("i18n::t") {
            rest = &rest[at + "i18n::t".len()..];
            rest = rest.strip_prefix("_with").unwrap_or(rest);
            let Some(open) = rest.find('(') else {
                continue;
            };
            let rest = &rest[open + 1..];
            let Some(quote) = rest.find('"') else {
                continue;
            };
            let after = &rest[quote + 1..];
            let Some(end) = after.find('"') else {
                continue;
            };
            let key = &after[..end];
            if key.starts_with("command.") || key.starts_with("cmd.") || key.starts_with("clap.") {
                keys.push(key.to_string());
            }
        }
        // The **table** of clap's own words names its rows the same way, and
        // the **counted** sentences name their three rows: every string that
        // looks like a key is a key the code reads.
        for literal in string_literals(&code) {
            // A **built** key — `command.{path}.about` — is not a key of the
            // catalogue: the rows it names are.
            if literal.contains('{') || literal.contains('}') {
                continue;
            }
            if literal.starts_with("command.")
                || literal.starts_with("cmd.")
                || literal.starts_with("clap.")
            {
                keys.push(literal);
            }
        }
    }
    assert!(
        !keys.is_empty(),
        "the scan found no catalogue key in the code"
    );
    for key in keys {
        assert!(
            row("en", &key).is_some(),
            "the English catalogue has no row for `{key}`"
        );
        assert!(
            row("sr-Latn", &key).is_some(),
            "the Serbian catalogue has no row for `{key}`"
        );
    }
}

/// The **string literals** of a text — every `"…"` it holds.
fn string_literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut value = String::new();
            let mut j = i + 1;
            let mut escaped = false;
            while j < bytes.len() {
                let c = bytes[j] as char;
                if escaped {
                    value.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    break;
                } else {
                    value.push(c);
                }
                j += 1;
            }
            out.push(value);
            i = j;
        }
        i += 1;
    }
    out
}

/// The commands the **wiring** is proved on.
///
/// The orphan test above walks **every** command of the tree (and it is
/// cheap: it reads the catalogue, it starts no program). This one starts the
/// program, and a program costs a second — so it walks a **sample** that
/// covers the shapes: a plain command, a command with a subcommand, a
/// subcommand of a subcommand, and the two commands whose subcommands live in
/// another file.
#[cfg(feature = "trust")]
const SAMPLE: &[&str] = &[
    "hosts",
    "config",
    "config get",
    "bookmark tag add",
    "macro play",
    "tunnel add",
    "exec",
];

#[cfg(not(feature = "trust"))]
const SAMPLE: &[&str] = &["hosts", "config", "config get", "bookmark tag add"];

/// The **guard**: no English sentence reaches the terminal without a row.
///
/// The scan walks every print of the crate and reads the **format string** —
/// the first literal of the call. What is left of it once the placeholders
/// are taken away is what the program says **in its own words**, and it must
/// not be English: a sentence a person reads is a row of the catalogue.
///
/// The allow-list is for the **machine's** own output — a path, a settings
/// assignment, the name of an ssh directive. Those are the names of things,
/// not sentences.
#[test]
fn no_english_sentence_reaches_the_terminal_without_a_catalogue_row() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&source, &mut files);
    assert!(!files.is_empty(), "the scan found no source file at all");
    let mut findings: Vec<String> = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("the source is readable");
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        for (line, literal) in format_strings(&text) {
            let spoken = without_placeholders(&literal);
            if spoken.trim().is_empty() {
                continue;
            }
            if MACHINE_OUTPUT.iter().any(|allowed| *allowed == literal) {
                continue;
            }
            if !english_words(&spoken).is_empty() {
                findings.push(format!("{name}:{line}  {literal:?}"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "these sentences reach the terminal without a catalogue row:\n{}",
        findings.join("\n")
    );
}

/// The **machine's** own output — the names of things, not sentences.
const MACHINE_OUTPUT: &[&str] = &[
    // The settings' own assignment — `key = value`, the shape a file has.
    "{key} = {value}",
    "{k} = {}",
    // The ssh config's own directives — the names the config file uses.
    "  {label:<24} {v}{}",
    // The **completion script** — the shell's own words, not a sentence.
    "# emt completions for bash.",
    "# Generated by `emt completions bash` — regenerate it; do not edit it.",
];

/// The files that **build** their answers into an `Output` instead of
/// printing them — the AI commands, the SFTP commands and the SCP side of
/// them.
///
/// The guard above reads the **print macros**, because those are the sentences
/// that reach the terminal as they happen. These three files answer through
/// the other door: the answer is built and handed over, and the scan has to
/// read **every literal** of the file to see it.
const OUTPUT_FILES: &[&str] = &["cmd_ai.rs", "cmd_secret.rs", "cmd_sftp.rs", "scp_side.rs"];

/// The **machine's** own words in those files: the placeholder names of the
/// rows, the flags of the REPL's own commands and the fields of the JSON
/// documents. They are the names of things, not sentences.
const OUTPUT_MACHINE_WORDS: &[&str] = &[
    // The **placeholder names** of the rows.
    "what",
    "where",
    "how",
    // The REPL's own **flags**.
    "-a",
    "-A",
    // The **fields** of the JSON documents.
    "has_key",
    // The **`df`** line — the machine's own report of the filesystem. The
    // scan keeps the escaped character as it is (`\n` reads as `n`), so the
    // row is written the way the scan reads it.
    "  filesystem  {block_size:>12} bytes per block, {blocks:>10} blocks, \n         {used:>10} used, {free:>10} free, {available:>10} available, {capacity}% usedn",
];

/// The **second guard**: no English sentence is built into an `Output`
/// without a row.
///
/// The scan walks every literal of the three files that answer through an
/// `Output` and asks the same question the print guard asks: what is left of
/// it once the placeholders are taken away must not be English. A **catalogue
/// key** is not a sentence — it is the name of the row that is — and the
/// machine's own words are on the list.
#[test]
fn an_output_built_answer_has_a_catalogue_row() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&source, &mut files);
    assert!(!files.is_empty(), "the scan found no source file at all");
    let mut findings: Vec<String> = Vec::new();
    for file in files {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if !OUTPUT_FILES.contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&file).expect("the source is readable");
        // The **test module** is not the program's own speech.
        let text = text.split("#[cfg(test)]").next().unwrap_or(&text);
        for (line, literal) in literals(text) {
            // A **catalogue key** names the row; it is not a sentence.
            if literal.starts_with("cmd.")
                || literal.starts_with("command.")
                || literal.starts_with("clap.")
            {
                continue;
            }
            if OUTPUT_MACHINE_WORDS.contains(&literal.as_str()) {
                continue;
            }
            let spoken = without_placeholders(&literal);
            if spoken.trim().is_empty() {
                continue;
            }
            if !english_words(&spoken).is_empty() {
                findings.push(format!("{name}:{line}  {literal:?}"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "these sentences are built into an Output without a catalogue row:\n{}",
        findings.join("\n")
    );
}

/// The **core crates** whose faults name a row of the catalogue.
///
/// The crates do not read the catalogue: they **name** the row and the data
/// ([`emuterra_session::settings::ConfigError::sentence`] and its kin), and
/// the front end that speaks the language reads the row where it shows the
/// fault.
const CORE_CRATES: &[&str] = &[
    "emuterra-core",
    "emuterra-session",
    "emuterra-secrets",
    "emuterra-ai",
];

/// The **guard**: every row a core fault names is a row of both catalogues.
///
/// The scan walks the sources of the four crates and asks the catalogues for
/// every row key they name. A row that is in one catalogue and not in the
/// other is a fault that one language can say and the other cannot.
#[test]
fn every_core_fault_row_is_in_both_catalogues() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for krate in CORE_CRATES {
        let source = root.join("crates").join(krate).join("src");
        let mut files = Vec::new();
        collect_rs(&source, &mut files);
        assert!(
            !files.is_empty(),
            "the scan found no source file in {krate}"
        );
        for file in files {
            let text = std::fs::read_to_string(&file).expect("the source is readable");
            for (line, literal) in literals(&text) {
                if !literal.starts_with("fault.") {
                    continue;
                }
                assert!(
                    row("en", &literal).is_some(),
                    "the English catalogue has no row for `{literal}` ({krate}:{line})"
                );
                assert!(
                    row("sr-Latn", &literal).is_some(),
                    "the Serbian catalogue has no row for `{literal}` ({krate}:{line})"
                );
            }
        }
    }
}

/// Every **string literal** of a text — with the line it is on.
///
/// The **test module** of a file is skipped: a test's own words are the
/// test's, and a test that proves the English answer says the English answer.
fn literals(text: &str) -> Vec<(usize, String)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    // A **comment** is prose, not the program's speech: the scan skips the
    // lines that are comments.
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let rest = &text[i + 1..];
            let line = rest.split('\n').next().unwrap_or("");
            if line.trim_start().starts_with("//") {
                i += 1 + line.len();
                continue;
            }
        }
        if bytes[i] == b'\'' {
            // A **character literal** — `'"'` is a quote, not the start of a
            // string.
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'\'' {
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if bytes[i] == b'"' {
            let mut value = String::new();
            let mut j = i + 1;
            let mut escaped = false;
            while j < bytes.len() {
                let c = bytes[j] as char;
                if escaped {
                    value.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    break;
                } else {
                    value.push(c);
                }
                j += 1;
            }
            out.push((text[..i].lines().count() + 1, value));
            i = j;
        }
        i += 1;
    }
    out
}

/// The English words a **sentence** is made of.
///
/// A short list of function words is enough: a format string that says
/// something to a person has one of them in it, and a path, a number or a
/// directive's name has none.
const ENGLISH_WORDS: &[&str] = &[
    "the", "is", "are", "was", "were", "not", "no", "cannot", "could", "would", "should", "must",
    "may", "can", "this", "that", "it", "in", "on", "for", "with", "from", "but", "or", "if",
    "one", "all", "more", "use", "used", "has", "have", "does", "need", "needs", "say", "says",
    "and", "to", "of", "a", "an", "be", "by", "at", "as", "so", "what", "which", "when", "where",
    "why", "how", "into", "only", "also", "than", "them", "they", "there", "here", "each", "every",
];

/// The English words of a text — the ones that make it a sentence.
fn english_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_ascii_lowercase())
        .filter(|word| ENGLISH_WORDS.contains(&word.as_str()))
        .collect()
}

/// The text of a format string **without** its placeholders.
fn without_placeholders(literal: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in literal.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The **format string** of every print of a file — the first literal of the
/// call — with the line it is on.
///
/// The calls are the **print macros** — the ones that write to the terminal
/// as they go. The answers a command **builds** into an `Output` (the `Output`
/// of the AI and the SCP commands, the crash reporter's bundle) are another
/// task's files, and they are named in the ledger's row.
fn format_strings(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for name in ["println!(", "eprintln!(", "print!(", "eprint!("] {
        let mut from = 0usize;
        while let Some(at) = text[from..].find(name) {
            let start = from + at;
            from = start + name.len();
            let body_start = from;
            let Some(end) = matching_paren(text, body_start - 1) else {
                continue;
            };
            let body = &text[body_start..end];
            if let Some(literal) = first_literal(body) {
                out.push((text[..start].lines().count() + 1, literal));
            }
        }
    }
    out.sort();
    out
}

/// The `)` that closes the `(` at `open`, or `None`.
fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else {
            match c {
                '"' => in_string = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// The first string literal of a text, without its quotes.
fn first_literal(body: &str) -> Option<String> {
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut out = String::new();
            let mut j = i + 1;
            let mut escaped = false;
            while j < bytes.len() {
                let c = bytes[j] as char;
                if escaped {
                    out.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    return Some(out);
                } else {
                    out.push(c);
                }
                j += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

#[test]
fn every_command_answers_in_the_catalogue_language() {
    let (dir, path) = settings("sr-Latn");
    for command in SAMPLE {
        let key = key_of(command);
        let serbian = row("sr-Latn", &key).expect("the Serbian row is there");
        let english = row("en", &key).expect("the English row is there");
        let mut arguments = arguments_of(command);
        arguments.push("-h");
        let output = run(&path, &arguments);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains(&serbian),
            "`{command}` does not say its Serbian sentence: {text}"
        );
        if english != serbian {
            assert!(
                !text.contains(&english),
                "`{command}` still says its English sentence: {text}"
            );
        }
    }
    drop(dir);
}

/// **No output shows an unfilled placeholder**.
///
/// The catalogue's rows carry `{ $name }` placeholders and **the caller fills
/// them**. A placeholder that reaches the terminal is a sentence with a hole
/// in it — the shipped summary of `emt hosts` ended in *"— { $what }"*
/// in **both** languages, because the row asked for a clause that no caller
/// passed.
///
/// The guard runs the commands whose sentences carry placeholders and reads
/// what the terminal got: a `{ $` in the output is a hole nobody filled.
#[test]
fn no_output_shows_an_unfilled_placeholder() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web-1\n\
         \x20 HostName 192.0.2.10\n\
         \x20 User root\n\
         Host web-2\n\
         \x20 HostName 192.0.2.11\n\
         \x20 User root\n",
    )
    .expect("the config is written");
    for language in ["en", "sr-Latn"] {
        let (settings_dir, settings_path) = settings(language);
        let output = crate::test_profile::cli()
            .args(["hosts", "--ssh-config"])
            .arg(&config)
            .arg("--config")
            .arg(&settings_path)
            .env("NO_COLOR", "1")
            .output()
            .expect("emuterra starts");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !text.contains("{ $"),
            "the output shows an unfilled placeholder: {text}"
        );
        assert!(
            text.contains("web-1"),
            "the hosts are not listed, so the guard proves nothing: {text}"
        );
        drop(settings_dir);
    }
    drop(dir);
}

/// **The help shows no Markdown marker**.
///
/// The catalogue's rows carried the markup of the project's own documents —
/// `**bold**` — and the terminal showed the asterisks: *"ai — The **AI** —
/// its key, its setup…"*. A catalogue value is a **shipped string**: the
/// window draws it and the command line prints it, and neither of them
/// renders Markdown.
///
/// The guard reads the **short** and the **long** help of the commands in
/// **both** languages: a `**` in the output is markup that reached a person.
#[test]
fn the_help_shows_no_markdown_marker() {
    for language in ["en", "sr-Latn"] {
        let (dir, path) = settings(language);
        for command in ["hosts", "config", "bookmark add", "doctor"] {
            let arguments = arguments_of(command);
            for flag in ["-h", "--help"] {
                let mut call = arguments.clone();
                call.push(flag);
                let output = run(&path, &call);
                let text = String::from_utf8_lossy(&output.stdout);
                assert!(
                    !text.contains("**"),
                    "`{command} {flag}` shows a Markdown marker: {text}"
                );
            }
        }
        // The program's own help — the commands it lists and the flags it
        // carries.
        for flag in ["-h", "--help"] {
            let output = run(&path, &[flag]);
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(
                !text.contains("**"),
                "the program's own `{flag}` shows a Markdown marker: {text}"
            );
        }
        drop(dir);
    }
}

#[test]
fn clap_s_own_words_are_in_the_catalogue_language() {
    let (dir, path) = settings("sr-Latn");
    let output = run(&path, &["--help"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("Upotreba:"),
        "the usage heading is not Serbian: {text}"
    );
    assert!(
        text.contains("Komande:"),
        "the commands heading is not Serbian: {text}"
    );
    for english in ["Usage:", "Options:", "Commands:", "Arguments:"] {
        assert!(
            !text.contains(english),
            "clap's own `{english}` is still there: {text}"
        );
    }
    // A **usage fault** — clap's own `error:` and its own sentences.
    let output = run(&path, &["--nonsense"]);
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("greška:"),
        "the fault is not in Serbian: {text}"
    );
    assert!(
        !text.contains("error:"),
        "clap's own `error:` is still there: {text}"
    );
    drop(dir);
}

#[test]
fn a_commands_answer_is_in_the_catalogue_language() {
    let (dir, path) = settings("sr-Latn");
    let output = run(&path, &["bookmark", "rm", "not-a-bookmark"]);
    let text = String::from_utf8_lossy(&output.stderr);
    let serbian = row("sr-Latn", "cmd.bookmark.not-found").expect("the Serbian row is there");
    let expected = serbian.replace("{ $name }", "not-a-bookmark");
    assert!(
        text.contains(&expected),
        "the answer is not the catalogue's: {text}"
    );
    let english = row("en", "cmd.bookmark.not-found").expect("the English row is there");
    let english = english.replace("{ $name }", "not-a-bookmark");
    assert!(
        !text.contains(&english),
        "the English answer is still there: {text}"
    );
    drop(dir);
}

#[test]
fn the_english_help_says_what_the_catalogue_says() {
    let (dir, path) = settings("en");
    for command in SAMPLE {
        let key = key_of(command);
        let english = row("en", &key).expect("the English row is there");
        let mut arguments = arguments_of(command);
        arguments.push("-h");
        let output = run(&path, &arguments);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains(&english),
            "`{command}` does not say what the English catalogue says: {text}"
        );
    }
    // The **flags of the program** — the rows the root's help carries.
    let output = run(&path, &["-h"]);
    let text = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "json",
        "window",
        "config",
        "ssh_config",
        "bookmarks",
        "vault",
        "profile",
        "quiet",
        "verbose",
        "yes",
        "timeout",
        "color",
    ] {
        let key = format!("command.{flag}.help");
        let english = row("en", &key).expect("the English row is there");
        assert!(
            text.contains(&english),
            "the program does not say what the English catalogue says about `{flag}`: {text}"
        );
    }
    drop(dir);
}

#[test]
#[cfg(feature = "trust")]
fn the_editors_own_fault_is_said_in_the_catalogue_language() {
    let (dir, path) = settings("sr-Latn");
    let output = run(&path, &["edit", "not-a-host-path"]);
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("nije fajl na hostu"),
        "the fault is not in Serbian: {text}"
    );
    assert!(
        !text.contains("is not a file on a host"),
        "the English fault is still there: {text}"
    );
    drop(dir);
}

/// The `.rs` files of a directory, recursively.
fn collect_rs(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, files);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            files.push(path);
        }
    }
}
