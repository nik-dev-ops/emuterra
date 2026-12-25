//! The **command classifier** — what a command would do, read from its text.
//!
//! Under the levels `auto-nondestructive`, `auto-all` and
//! `auto-all-destructive` a command is no longer always asked about; this
//! module says whether it is **safe**, **destructive**, **denied** or
//! **unknown**.
//!
//! The module is pure: text in, verdict out. It reads no file and runs
//! nothing. What it cannot see (a program that acts on its own, a file the
//! agent did not upload in this session) is **Unknown**, and Unknown is never
//! Safe.

use std::collections::HashMap;

use emuterra_session::defaults;
use emuterra_session::settings::Settings;

/// The largest script content the classifier reads; more is Unknown.
pub const MAX_CONTENT_BYTES: usize = 1024 * 1024;

/// What the text is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A shell command line.
    Shell,
    /// SQL.
    Sql,
    /// The content of a script file with that extension (no dot).
    Script(String),
}

impl Kind {
    /// The kind of a script extension (`sql`, `sh`, ...).
    pub fn of_extension(ext: &str) -> Kind {
        Kind::Script(ext.trim_start_matches('.').to_ascii_lowercase())
    }
}

/// The classifier's answer. Ordered by badness: `Denied` is the worst.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing in the text changes anything, as far as the rules can see.
    Safe,
    /// Matches a destructive rule.
    Destructive(String),
    /// Matches a deny rule.
    Denied(String),
    /// The text cannot be classified, and the reason says why.
    Unknown(String),
}

impl Verdict {
    fn rank(&self) -> u8 {
        match self {
            Verdict::Safe => 0,
            Verdict::Unknown(_) => 1,
            Verdict::Destructive(_) => 2,
            Verdict::Denied(_) => 3,
        }
    }

    /// The worse of two verdicts (Denied > Destructive > Unknown > Safe).
    pub fn worst(self, other: Verdict) -> Verdict {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }

    /// The rule or the reason, `None` for Safe.
    pub fn rule(&self) -> Option<&str> {
        match self {
            Verdict::Safe => None,
            Verdict::Destructive(r) | Verdict::Denied(r) | Verdict::Unknown(r) => Some(r),
        }
    }

    /// The word for the audit and the panel: `safe`, `destructive`, `deny`,
    /// `unknown`.
    pub fn word(&self) -> &'static str {
        match self {
            Verdict::Safe => "safe",
            Verdict::Destructive(_) => "destructive",
            Verdict::Denied(_) => "deny",
            Verdict::Unknown(_) => "unknown",
        }
    }

    /// `destructive (rm)` — the form the audit and the activity log carry.
    pub fn describe(&self) -> String {
        match self.rule() {
            Some(rule) => format!("{} ({rule})", self.word()),
            None => self.word().to_string(),
        }
    }

    /// The panel's reason line: `Destructive: rm`.
    pub fn reason_line(&self) -> String {
        let label = match self {
            Verdict::Safe => "Safe",
            Verdict::Destructive(_) => "Destructive",
            Verdict::Denied(_) => "Denied",
            Verdict::Unknown(_) => "Unknown",
        };
        match self.rule() {
            Some(rule) => format!("{label}: {rule}"),
            None => label.to_string(),
        }
    }
}

/// The three rule lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSet {
    /// `ai.mcp.rules.deny`
    pub deny: Vec<String>,
    /// `ai.mcp.rules.destructive`
    pub destructive: Vec<String>,
    /// `ai.mcp.rules.safe`
    pub safe: Vec<String>,
}

impl RuleSet {
    /// The schema's defaults.
    pub fn defaults() -> RuleSet {
        RuleSet {
            deny: defaults::default_list("ai.mcp.rules.deny"),
            destructive: defaults::default_list("ai.mcp.rules.destructive"),
            safe: defaults::default_list("ai.mcp.rules.safe"),
        }
    }

    /// The lists out of the settings; an absent key falls back to its default.
    pub fn from_settings(settings: &Settings) -> RuleSet {
        let list = |key: &str| {
            settings
                .get_list(key)
                .unwrap_or_else(|| defaults::default_list(key))
        };
        RuleSet {
            deny: list("ai.mcp.rules.deny"),
            destructive: list("ai.mcp.rules.destructive"),
            safe: list("ai.mcp.rules.safe"),
        }
    }
}

/// The files the agent uploaded in this session: key to the verdict of their
/// content. The key is whatever the caller normalises a path to (the host and
/// the full path).
#[derive(Debug, Clone, Default)]
pub struct Uploads {
    map: HashMap<String, Verdict>,
}

impl Uploads {
    /// Remembers the verdict of an uploaded file.
    pub fn insert(&mut self, path: &str, verdict: Verdict) {
        self.map.insert(normalize_path(path), verdict);
    }

    /// The verdict of an uploaded file, if the agent uploaded it.
    pub fn get(&self, path: &str) -> Option<&Verdict> {
        self.map.get(&normalize_path(path))
    }
}

/// The path as the map keys it: no `./`, no doubled or trailing slash.
pub fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let absolute = path.starts_with('/');
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// The programs that open a connection to **another host**.
///
/// A command that starts one leaves the session it was typed in, so it is
/// asked about under every permission level.
const HOP_PROGRAMS: &[&str] = &[
    "ssh",
    "scp",
    "sftp",
    "rsync",
    "mosh",
    "telnet",
    "rlogin",
    "rsh",
    "autossh",
    "sshpass",
    "sshfs",
    "ssh-copy-id",
    "ssh.exe",
    "scp.exe",
    "sftp.exe",
    "telnet.exe",
    "plink",
    "pscp",
];

/// The program with which `text` would connect to another host, if there is
/// one: it is found behind `sudo`, in a pipe, in `bash -c` and in a
/// substitution, because the shell reader of this module is what looks for it.
///
/// `scripts` are the uploaded scripts that were themselves found to connect.
/// A program that connects by itself, an alias or a variable cannot be seen.
pub fn connects_elsewhere(text: &str, kind: &Kind, scripts: &Uploads) -> Option<String> {
    let rules = RuleSet {
        deny: HOP_PROGRAMS.iter().map(|p| p.to_string()).collect(),
        destructive: Vec::new(),
        safe: Vec::new(),
    };
    match classify_with(text, kind, &rules, scripts) {
        Verdict::Denied(program) => Some(program),
        _ => None,
    }
}

/// The words after which a command is another program's business: a rule that
/// ended there would allow any command at all.
const RUNS_ANYTHING: &[&str] = &["exec", "run", "eval", "shell", "sh", "bash"];
/// The programs that run what their arguments say.
const RUNS_ARGUMENTS: &[&str] = &[
    "sudo", "doas", "su", "env", "xargs", "awk", "gawk", "eval", "exec", "source", ".", "find",
    "vi", "vim", "nano", "make", "watch", "parallel", "nsenter", "chroot", "screen", "tmux",
];

/// The **rule** a person may remember for this command ("cargo test"), or
/// `None` when no rule narrow enough describes it.
///
/// Only one plain command has one: a pipe, a redirection, a substitution, a
/// variable, an assignment, a path, a shell, an interpreter or a program that
/// runs its arguments has none, and neither has a command the deny or
/// destructive list names.
pub fn rule_to_remember(text: &str, rules: &RuleSet) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(['\n', '\r', '$', '`', '<', '>', '|', '&', ';', '(', ')']) {
        return None;
    }
    let words: Vec<String> = tokenize(text).into_iter().map(|t| t.s).collect();
    let program = words.first()?.as_str();
    let plain = |w: &str| {
        w.starts_with(|c: char| c.is_ascii_alphabetic())
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let refused = |list: &[&str]| list.contains(&program);
    if !plain(program)
        || refused(SHELLS)
        || refused(INTERPRETERS)
        || refused(SQL_CLIENTS)
        || refused(RUNS_ARGUMENTS)
        || refused(LEADING_KEYWORDS)
        || refused(SKIP_SEGMENTS)
        || matches!(
            classify(text, &Kind::Shell, rules),
            Verdict::Denied(_) | Verdict::Destructive(_)
        )
        || connects_elsewhere(text, &Kind::Shell, &Uploads::default()).is_some()
    {
        return None;
    }
    // A rule of the safe list that covers the command is already the shape a
    // person wrote for it.
    if let Some(rule) = match_list(&rules.safe, &words, true, false) {
        return Some(rule);
    }
    let subcommand = |w: &&String| {
        w.len() <= 20
            && w.starts_with(|c: char| c.is_ascii_lowercase())
            && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')
    };
    let mut rule = vec![program.to_string()];
    match words.get(1).filter(subcommand) {
        None => {}
        Some(first) if first == "run" => {
            // `npm run test` is a rule; `docker run IMAGE` is not.
            rule.extend([first.clone(), words.get(2).filter(subcommand)?.clone()]);
            if !matches!(program, "npm" | "pnpm" | "yarn" | "bun") {
                return None;
            }
        }
        Some(first) if RUNS_ANYTHING.contains(&first.as_str()) => return None,
        Some(first) => rule.push(first.clone()),
    }
    Some(rule.join(" "))
}

/// Whether remembered rules alone cover the whole command: every part of it is
/// on `granted`, and nothing in it is on the deny or destructive list.
pub fn covered_by(text: &str, granted: &[String], rules: &RuleSet) -> bool {
    if granted.is_empty() || text.trim().is_empty() {
        return false;
    }
    let rules = RuleSet {
        deny: rules.deny.clone(),
        destructive: rules.destructive.clone(),
        safe: granted.to_vec(),
    };
    classify(text, &Kind::Shell, &rules) == Verdict::Safe
}

/// Classifies `text` with no uploaded files known.
pub fn classify(text: &str, kind: &Kind, rules: &RuleSet) -> Verdict {
    classify_with(text, kind, rules, &Uploads::default())
}

/// Classifies bytes of a file: binary or over 1 MiB is Unknown.
pub fn classify_bytes(bytes: &[u8], kind: &Kind, rules: &RuleSet) -> Verdict {
    if bytes.len() > MAX_CONTENT_BYTES {
        return Verdict::Unknown("the content is larger than 1 MiB".to_string());
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Verdict::Unknown("the content is not text".to_string());
    };
    if text.contains('\0') {
        return Verdict::Unknown("the content is binary".to_string());
    }
    classify(text, kind, rules)
}

/// Classifies `text`; a command that runs a file the agent uploaded takes that
/// file's verdict from `uploads`.
pub fn classify_with(text: &str, kind: &Kind, rules: &RuleSet, uploads: &Uploads) -> Verdict {
    if text.len() > MAX_CONTENT_BYTES {
        return Verdict::Unknown("the text is larger than 1 MiB".to_string());
    }
    let cx = Cx { rules, uploads };
    match kind {
        Kind::Shell => classify_shell(&cx, text, 0),
        Kind::Sql => classify_sql(&cx, text),
        Kind::Script(ext) => match ext.as_str() {
            "sql" => classify_sql(&cx, text),
            "sh" | "bash" => classify_shell(&cx, text, 0),
            other => Verdict::Unknown(format!("there is no classifier for .{other} files")),
        },
    }
}

struct Cx<'a> {
    rules: &'a RuleSet,
    uploads: &'a Uploads,
}

const MAX_DEPTH: usize = 6;

// ---------------------------------------------------------------------------
// Rule matching
// ---------------------------------------------------------------------------

fn rule_words(rule: &str) -> Vec<&str> {
    rule.split_whitespace().collect()
}

fn is_sql_word(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_uppercase())
}

fn word_matches(rule_word: &str, token: &str, fold: bool) -> bool {
    let eq = |a: &str, b: &str| {
        if fold {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    rule_word.split('|').any(|alt| {
        if alt.len() > 1 && alt.ends_with('=') {
            // `if=` matches `if=/dev/zero`.
            token.len() >= alt.len()
                && token.is_char_boundary(alt.len())
                && eq(&token[..alt.len()], alt)
        } else {
            eq(alt, token)
        }
    })
}

/// Loose match, for deny and destructive: the first rule word is the command,
/// the others appear later in order.
fn loose_match(rule: &str, words: &[String], sql: bool) -> bool {
    let rw = rule_words(rule);
    let Some(first) = rw.first() else {
        return false;
    };
    let Some(cmd) = words.first() else {
        return false;
    };
    let fold = is_sql_word(first.split('|').next().unwrap_or("")) && sql;
    if !word_matches(first, cmd, fold) {
        return false;
    }
    let mut at = 1;
    for w in &rw[1..] {
        let mut found = false;
        while at < words.len() {
            let hit = word_matches(w, &words[at], fold);
            at += 1;
            if hit {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

/// Strict match, for safe: the non-flag rule words are the leading tokens, the
/// flag words appear anywhere after.
fn strict_match(rule: &str, words: &[String], sql: bool) -> bool {
    let rw = rule_words(rule);
    let Some(first) = rw.first() else {
        return false;
    };
    let fold = is_sql_word(first.split('|').next().unwrap_or("")) && sql;
    let mut at = 0;
    let mut flags: Vec<&str> = Vec::new();
    for w in &rw {
        if w.starts_with('-') {
            flags.push(w);
        } else {
            if at >= words.len() || !word_matches(w, &words[at], fold) {
                return false;
            }
            at += 1;
        }
    }
    flags
        .iter()
        .all(|f| words[at..].iter().any(|t| word_matches(f, t, fold)))
}

fn match_list(rules: &[String], words: &[String], strict: bool, sql: bool) -> Option<String> {
    rules
        .iter()
        .find(|rule| {
            if strict {
                strict_match(rule, words, sql)
            } else {
                loose_match(rule, words, sql)
            }
        })
        .cloned()
}

/// A verdict out of the three lists for a command's words.
fn list_verdict(cx: &Cx<'_>, words: &[String], sql: bool) -> Verdict {
    if let Some(rule) = match_list(&cx.rules.deny, words, false, sql) {
        return Verdict::Denied(rule);
    }
    if let Some(rule) = match_list(&cx.rules.destructive, words, false, sql) {
        return Verdict::Destructive(rule);
    }
    if match_list(&cx.rules.safe, words, true, sql).is_some() {
        return Verdict::Safe;
    }
    Verdict::Unknown(format!(
        "`{}` is on no rule list",
        words.first().map(String::as_str).unwrap_or("")
    ))
}

// ---------------------------------------------------------------------------
// Shell
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Tok {
    s: String,
    /// An unquoted redirection operator: `>`, `>>`, `<`.
    op: bool,
}

/// Removes `$(...)`, `<(...)`, `>(...)` and backtick substitutions (outside
/// single quotes); the inner texts are returned, and the outer text keeps a
/// `$_` marker where each was.
fn extract_substitutions(text: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut subs = Vec::new();
    let mut i = 0;
    let mut single = false;
    while i < chars.len() {
        let c = chars[i];
        if single {
            out.push(c);
            if c == '\'' {
                single = false;
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                out.push(c);
                if i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                }
                i += 2;
            }
            '\'' => {
                single = true;
                out.push(c);
                i += 1;
            }
            '$' | '<' | '>' if chars.get(i + 1) == Some(&'(') => {
                let start = i + 2;
                let mut depth = 1;
                let mut j = start;
                while j < chars.len() && depth > 0 {
                    match chars[j] {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                let end = if depth == 0 { j - 1 } else { j };
                subs.push(chars[start..end.min(chars.len())].iter().collect());
                out.push_str("$_");
                i = j;
            }
            '`' => {
                let start = i + 1;
                let mut j = start;
                while j < chars.len() && chars[j] != '`' {
                    if chars[j] == '\\' {
                        j += 1;
                    }
                    j += 1;
                }
                subs.push(chars[start..j.min(chars.len())].iter().collect::<String>());
                out.push_str("$_");
                i = j + 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    (out, subs)
}

/// Splits one logical line at unquoted `;`, `&`, `&&`, `|`, `||`.
fn split_segments(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut segs = Vec::new();
    let mut cur = String::new();
    let (mut single, mut double) = (false, false);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if single {
            cur.push(c);
            if c == '\'' {
                single = false;
            }
        } else if double {
            cur.push(c);
            if c == '\\' && i + 1 < chars.len() {
                cur.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                double = false;
            }
        } else {
            match c {
                '\\' => {
                    cur.push(c);
                    if i + 1 < chars.len() {
                        cur.push(chars[i + 1]);
                        i += 1;
                    }
                }
                '\'' => {
                    single = true;
                    cur.push(c);
                }
                '"' => {
                    double = true;
                    cur.push(c);
                }
                '&' if (i > 0 && matches!(chars[i - 1], '>' | '<'))
                    || chars.get(i + 1) == Some(&'>') =>
                {
                    cur.push(c);
                }
                ';' | '&' | '|' => segs.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            }
        }
        i += 1;
    }
    segs.push(cur);
    segs
}

fn tokenize(seg: &str) -> Vec<Tok> {
    let chars: Vec<char> = seg.chars().collect();
    let mut toks: Vec<Tok> = Vec::new();
    let mut cur = String::new();
    let mut started = false;
    let (mut single, mut double) = (false, false);
    let mut i = 0;
    macro_rules! flush {
        () => {
            if started {
                toks.push(Tok {
                    s: std::mem::take(&mut cur),
                    op: false,
                });
                started = false;
            }
        };
    }
    while i < chars.len() {
        let c = chars[i];
        if single {
            if c == '\'' {
                single = false;
            } else {
                cur.push(c);
            }
        } else if double {
            match c {
                '"' => double = false,
                '\\' if matches!(chars.get(i + 1), Some('"' | '\\' | '$' | '`')) => {
                    cur.push(chars[i + 1]);
                    i += 1;
                }
                _ => cur.push(c),
            }
        } else {
            match c {
                '\'' => {
                    single = true;
                    started = true;
                }
                '"' => {
                    double = true;
                    started = true;
                }
                '\\' => {
                    if let Some(&next) = chars.get(i + 1) {
                        if next != '\n' {
                            cur.push(next);
                            started = true;
                        }
                        i += 1;
                    }
                }
                c if c.is_whitespace() => flush!(),
                '(' | ')' => {
                    flush!();
                    toks.push(Tok {
                        s: c.to_string(),
                        op: false,
                    });
                }
                '&' if chars.get(i + 1) == Some(&'>') => {}
                '>' => {
                    flush!();
                    if chars.get(i + 1) == Some(&'>') {
                        i += 1;
                        toks.push(Tok {
                            s: ">>".into(),
                            op: true,
                        });
                    } else if chars.get(i + 1) == Some(&'&') {
                        // `>&2`, `>&-`: a descriptor, not a file.
                        i += 1;
                        let mut j = i + 1;
                        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '-') {
                            j += 1;
                        }
                        if j == i + 1 {
                            toks.push(Tok {
                                s: ">".into(),
                                op: true,
                            });
                        } else {
                            i = j - 1;
                        }
                    } else {
                        toks.push(Tok {
                            s: ">".into(),
                            op: true,
                        });
                    }
                }
                '<' => {
                    flush!();
                    if chars.get(i + 1) == Some(&'<') {
                        i += 1;
                        if chars.get(i + 1) == Some(&'<') {
                            i += 1;
                            toks.push(Tok {
                                s: "<<<".into(),
                                op: true,
                            });
                        } else {
                            toks.push(Tok {
                                s: "<<".into(),
                                op: true,
                            });
                        }
                    } else {
                        toks.push(Tok {
                            s: "<".into(),
                            op: true,
                        });
                    }
                }
                _ => {
                    cur.push(c);
                    started = true;
                }
            }
        }
        i += 1;
    }
    if started {
        toks.push(Tok { s: cur, op: false });
    }
    // Drop descriptor digits glued before a redirection (`2>`), and the
    // harmless `> /dev/null`.
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if toks[i].op
            && (toks[i].s == ">" || toks[i].s == ">>")
            && toks.get(i + 1).is_some_and(|t| t.s == "/dev/null")
        {
            i += 2;
            continue;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    out
}

const LEADING_KEYWORDS: &[&str] = &[
    "(", "{", "!", "then", "do", "else", "elif", "if", "while", "until",
];
const SKIP_SEGMENTS: &[&str] = &[
    "fi", "done", "esac", "}", ")", ";;", "for", "case", "select",
];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh"];
const INTERPRETERS: &[&str] = &[
    "python",
    "python2",
    "python3",
    "perl",
    "ruby",
    "node",
    "php",
    "pwsh",
    "powershell",
    "lua",
];
const SQL_CLIENTS: &[&str] = &["psql", "mysql", "mariadb", "sqlite3"];
const BIN_DIRS: &[&str] = &[
    "/bin/",
    "/sbin/",
    "/usr/bin/",
    "/usr/sbin/",
    "/usr/local/bin/",
    "/usr/local/sbin/",
];

fn is_assignment(word: &str) -> bool {
    let Some(eq) = word.find('=') else {
        return false;
    };
    let name = &word[..eq];
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Strips `sudo`, `env`, `nohup`, `time`, `xargs`, ... and assignments from the
/// front of the words.
fn strip_wrappers(mut words: Vec<String>) -> Vec<String> {
    loop {
        let Some(first) = words.first().cloned() else {
            return words;
        };
        if LEADING_KEYWORDS.contains(&first.as_str()) {
            words.remove(0);
            continue;
        }
        if is_assignment(&first) {
            words.remove(0);
            continue;
        }
        let base = first.rsplit('/').next().unwrap_or(&first).to_string();
        // Flags that take a separate argument.
        let takes: &[&str] = match base.as_str() {
            "sudo" | "doas" => &["-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U"],
            "xargs" => &["-n", "-I", "-P", "-d", "-L", "-s", "-E", "-a", "-l"],
            "nice" => &["-n"],
            "ionice" => &["-c", "-n", "-p"],
            "timeout" => &["-s", "-k"],
            "env" => &["-u", "-C", "-S"],
            "nohup" | "time" | "command" | "builtin" | "stdbuf" | "setsid" => &[],
            _ => return words,
        };
        // `env` alone is a command (it prints the environment).
        if base == "env" && words.len() == 1 {
            return words;
        }
        words.remove(0);
        while let Some(w) = words.first().cloned() {
            if w.starts_with('-') && w.len() > 1 {
                words.remove(0);
                if takes.contains(&w.as_str()) && !words.is_empty() {
                    words.remove(0);
                }
            } else if (base == "timeout" && w.chars().next().is_some_and(|c| c.is_ascii_digit()))
                || (base == "env" && is_assignment(&w))
            {
                words.remove(0);
            } else {
                break;
            }
        }
    }
}

/// Splits text into logical lines with their heredoc body, if any.
fn logical_lines(text: &str) -> Vec<(String, Option<String>)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let mut body = None;
        if let Some(pos) = line.find("<<") {
            if !line[pos..].starts_with("<<<") {
                let rest = line[pos + 2..].trim_start_matches('-').trim();
                let delim: String = rest
                    .trim_matches(|c| c == '\'' || c == '"')
                    .split(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == ';')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if !delim.is_empty() {
                    let mut b = Vec::new();
                    while i < lines.len() && lines[i].trim() != delim {
                        b.push(lines[i]);
                        i += 1;
                    }
                    i += 1;
                    body = Some(b.join("\n"));
                }
            }
        }
        out.push((line.to_string(), body));
    }
    out
}

fn classify_shell(cx: &Cx<'_>, text: &str, depth: usize) -> Verdict {
    if depth > MAX_DEPTH {
        return Verdict::Unknown("the command nests too deep to read".to_string());
    }
    let mut verdict = Verdict::Safe;
    for (line, heredoc) in logical_lines(text) {
        let (outer, subs) = extract_substitutions(&line);
        for sub in subs {
            verdict = verdict.worst(classify_shell(cx, &sub, depth + 1));
        }
        // A whole-text fallback for deny rules made of symbols only (`:(){`).
        for rule in &cx.rules.deny {
            if !rule.chars().any(|c| c.is_alphanumeric())
                && !rule.trim().is_empty()
                && normalize_space(&outer).contains(rule.trim())
            {
                verdict = verdict.worst(Verdict::Denied(rule.clone()));
            }
        }
        for seg in split_segments(&outer) {
            verdict = verdict.worst(classify_segment(cx, &seg, heredoc.as_deref(), depth));
        }
    }
    verdict
}

fn normalize_space(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn classify_segment(cx: &Cx<'_>, seg: &str, heredoc: Option<&str>, depth: usize) -> Verdict {
    let toks = tokenize(seg);

    // Redirections: a truncating `>` is a destructive word of its own; the
    // targets of `<` and `<<` are set aside.
    let mut words: Vec<String> = Vec::new();
    let mut redirect_out = false;
    let mut stdin_file: Option<String> = None;
    let mut herestring: Option<String> = None;
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if t.op {
            match t.s.as_str() {
                ">" => {
                    redirect_out = true;
                    i += 1;
                    if i < toks.len() && !toks[i].op {
                        i += 1;
                    }
                    continue;
                }
                ">>" | "<<" => {
                    i += 2;
                    continue;
                }
                "<" => {
                    if let Some(n) = toks.get(i + 1) {
                        stdin_file = Some(n.s.clone());
                    }
                    i += 2;
                    continue;
                }
                "<<<" => {
                    if let Some(n) = toks.get(i + 1) {
                        herestring = Some(n.s.clone());
                    }
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        words.push(t.s.clone());
        i += 1;
    }
    let words = strip_wrappers(words);

    let mut verdict = Verdict::Safe;
    if redirect_out {
        // Check the `>` rule against the list so that a person who edited the
        // list gets what they wrote; with no such rule it is still a write.
        let rule = cx
            .rules
            .destructive
            .iter()
            .find(|r| r.trim() == ">")
            .cloned()
            .unwrap_or_else(|| ">".to_string());
        verdict = Verdict::Destructive(rule);
    }
    if words.is_empty() {
        return verdict;
    }
    let first = words[0].clone();
    if SKIP_SEGMENTS.contains(&first.as_str()) {
        return verdict;
    }

    // Command position.
    if first.contains('$') {
        return verdict.worst(Verdict::Unknown(
            "a variable or a substitution is in the command position".to_string(),
        ));
    }
    if first.chars().any(|c| matches!(c, '*' | '?' | '[' | '{')) && first != "[" && first != "{" {
        return verdict.worst(Verdict::Unknown(
            "a pattern is in the command position".into(),
        ));
    }
    let mut norm = words.clone();
    if BIN_DIRS.iter().any(|d| first.starts_with(d)) {
        norm[0] = first.rsplit('/').next().unwrap_or(&first).to_string();
    }
    let cmd = norm[0].clone();

    // Deny and destructive rules apply to every command first.
    let by_list = list_verdict(cx, &norm, false);
    if matches!(by_list, Verdict::Denied(_) | Verdict::Destructive(_)) {
        return verdict.worst(by_list);
    }

    let by_special = special_command(
        cx,
        &norm,
        &cmd,
        stdin_file.as_deref(),
        herestring.as_deref(),
        heredoc,
        depth,
    );
    let own = match by_special {
        Some(v) => v,
        None => by_list,
    };
    // A command on the safe list can still be used in a way that writes.
    let own = match (&own, refine_safe(&norm)) {
        (Verdict::Safe, Some(v)) => v,
        _ => own,
    };
    verdict.worst(own)
}

/// The uses of a read-only command that are not read-only: `curl -o`, `sort
/// -o`, `date -s`, `mount DEVICE`, `git branch NEW`. Applied whenever a rule
/// list calls the command safe, so editing the list cannot widen them.
fn refine_safe(words: &[String]) -> Option<Verdict> {
    let cmd = words.first()?.as_str();
    let args = &words[1..];
    let has = |names: &[&str]| {
        args.iter().any(|a| {
            names
                .iter()
                .any(|n| a == n || (n.ends_with('=') && a.starts_with(n)))
        })
    };
    let unknown = |why: &str| Some(Verdict::Unknown(why.to_string()));
    match cmd {
        "curl" => {
            if has(&[
                "-o",
                "-O",
                "--output",
                "-X",
                "--request",
                "-d",
                "--data",
                "--data-binary",
                "--data-raw",
                "--data-urlencode",
                "-T",
                "--upload-file",
                "-F",
                "--form",
                "-K",
                "--config",
                "--remote-name",
                "-J",
                "-D",
                "--dump-header",
                "--output=",
                "--request=",
                "--data=",
                "--upload-file=",
            ]) || args.iter().any(|a| {
                a.starts_with("-o") && a.len() > 2 && !a.starts_with("--")
                    || a.starts_with("-X") && a.len() > 2
                    || a.starts_with("-d") && a.len() > 2 && !a.starts_with("--")
            }) {
                return unknown("`curl` writes a file or sends data");
            }
        }
        "date" if has(&["-s", "--set", "--set="]) => {
            return unknown("`date` sets the clock");
        }
        "sort" if has(&["-o", "--output", "--output="]) => {
            return unknown("`sort` writes a file");
        }
        "mount" if !args.is_empty() => return unknown("`mount` with arguments mounts"),
        "git" if args.first().map(String::as_str) == Some("branch") => {
            let rest = &args[1..];
            let reading = |a: &String| {
                matches!(
                    a.as_str(),
                    "-a" | "-r"
                        | "-v"
                        | "-vv"
                        | "--list"
                        | "-l"
                        | "--show-current"
                        | "--all"
                        | "--remotes"
                        | "--verbose"
                ) || a.starts_with("--format")
                    || a.starts_with("--sort")
                    || a.starts_with("--contains")
                    || a.starts_with("--merged")
                    || a.starts_with("--no-merged")
            };
            if !rest.iter().all(reading) {
                return unknown("`git branch` creates, renames or deletes");
            }
        }
        _ => {}
    }
    None
}

fn special_command(
    cx: &Cx<'_>,
    words: &[String],
    cmd: &str,
    stdin_file: Option<&str>,
    herestring: Option<&str>,
    heredoc: Option<&str>,
    depth: usize,
) -> Option<Verdict> {
    let args = &words[1..];
    match cmd {
        "eval" | "exec" => {
            return Some(Verdict::Unknown(format!(
                "`{cmd}` runs text that is not seen"
            )));
        }
        "source" | "." => {
            return Some(run_file(cx, args.first().map(String::as_str), cmd));
        }
        "find" => {
            if let Some(flag) = args.iter().find(|a| {
                matches!(
                    a.as_str(),
                    "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir" | "-fprint" | "-fls"
                )
            }) {
                return Some(Verdict::Destructive(format!("find {flag}")));
            }
        }
        "sed"
            if args
                .iter()
                .any(|a| a.starts_with("-i") || a == "--in-place") =>
        {
            return Some(Verdict::Destructive("sed -i".to_string()));
        }
        _ => {}
    }
    if SHELLS.contains(&cmd) || INTERPRETERS.contains(&cmd) {
        let is_shell = SHELLS.contains(&cmd);
        let inline_flags: &[&str] = if is_shell {
            &["-c"]
        } else {
            &["-c", "-e", "-Command", "-command"]
        };
        if let Some(pos) = args.iter().position(|a| inline_flags.contains(&a.as_str())) {
            let Some(content) = args.get(pos + 1) else {
                return Some(Verdict::Unknown(format!("`{cmd}` has no inline script")));
            };
            return Some(if is_shell {
                classify_shell(cx, content, depth + 1)
            } else {
                Verdict::Unknown(format!("an inline `{cmd}` script cannot be classified"))
            });
        }
        if let Some(body) = herestring.or(heredoc) {
            return Some(if is_shell {
                classify_shell(cx, body, depth + 1)
            } else {
                Verdict::Unknown(format!("a heredoc to `{cmd}` cannot be classified"))
            });
        }
        let file = args
            .iter()
            .find(|a| !a.starts_with('-'))
            .map(String::as_str)
            .or(stdin_file);
        return Some(match file {
            Some(path) => run_file(cx, Some(path), cmd),
            None => Verdict::Unknown(format!("`{cmd}` reads a script from its input")),
        });
    }
    if SQL_CLIENTS.contains(&cmd) {
        let mut verdict: Option<Verdict> = None;
        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            let next = args.get(i + 1);
            match a {
                "-c" | "--command" | "-e" | "--execute" => {
                    if let Some(sql) = next {
                        let v = classify_sql(cx, sql);
                        verdict = Some(verdict.map_or(v.clone(), |p| p.worst(v)));
                        i += 1;
                    }
                }
                "-f" | "--file" => {
                    if let Some(path) = next {
                        let v = run_file(cx, Some(path), cmd);
                        verdict = Some(verdict.map_or(v.clone(), |p| p.worst(v)));
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if let Some(path) = stdin_file {
            let v = run_file(cx, Some(path), cmd);
            verdict = Some(verdict.map_or(v.clone(), |p| p.worst(v)));
        }
        if let Some(body) = herestring.or(heredoc) {
            let v = classify_sql(cx, body);
            verdict = Some(verdict.map_or(v.clone(), |p| p.worst(v)));
        }
        return Some(verdict.unwrap_or_else(|| {
            Verdict::Unknown(format!("`{cmd}` is not given a statement or a file"))
        }));
    }
    if cmd.contains('/') {
        // `./x.sh`, `/opt/run`: a file to execute.
        return Some(run_file(cx, Some(cmd), "./"));
    }
    None
}

/// The verdict of running a file: the agent's upload, or Unknown.
fn run_file(cx: &Cx<'_>, path: Option<&str>, how: &str) -> Verdict {
    let Some(path) = path else {
        return Verdict::Unknown(format!("`{how}` names no file"));
    };
    match cx.uploads.get(path) {
        Some(v) => v.clone(),
        None => Verdict::Unknown(format!(
            "`{path}` was not uploaded by the agent in this session"
        )),
    }
}

// ---------------------------------------------------------------------------
// SQL
// ---------------------------------------------------------------------------

/// Removes comments and string literals; keeps the rest.
fn sql_strip(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '-' if chars.get(i + 1) == Some(&'-') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '#' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
                out.push(' ');
            }
            '\'' | '"' | '`' => {
                let q = c;
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if chars[i] == q {
                        if chars.get(i + 1) == Some(&q) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
                out.push_str(" ? ");
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn sql_words(stmt: &str) -> Vec<String> {
    stmt.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn classify_sql(cx: &Cx<'_>, text: &str) -> Verdict {
    let stripped = sql_strip(text);
    let mut verdict = Verdict::Safe;
    let mut any = false;
    for stmt in stripped.split(';') {
        let words = sql_words(stmt);
        if words.is_empty() {
            continue;
        }
        any = true;
        verdict = verdict.worst(classify_sql_statement(cx, &words));
    }
    if !any {
        return Verdict::Safe;
    }
    verdict
}

fn classify_sql_statement(cx: &Cx<'_>, words: &[String]) -> Verdict {
    let upper: Vec<String> = words.iter().map(|w| w.to_ascii_uppercase()).collect();
    // EXPLAIN ANALYZE runs the statement after it.
    if upper[0] == "EXPLAIN" {
        if let Some(pos) = upper.iter().position(|w| w == "ANALYZE") {
            if pos + 1 < upper.len() {
                return classify_sql_statement(cx, &words[pos + 1..]);
            }
        }
    }
    let by_list = list_verdict(cx, words, true);
    if let Verdict::Safe = by_list {
        let has_where = upper.iter().any(|w| w == "WHERE");
        if matches!(upper[0].as_str(), "DELETE" | "UPDATE") && !has_where {
            return Verdict::Destructive(format!("{} without WHERE", upper[0]));
        }
        if upper[0] == "SELECT"
            && upper
                .windows(2)
                .any(|w| w[0] == "INTO" && matches!(w[1].as_str(), "OUTFILE" | "DUMPFILE"))
        {
            return Verdict::Destructive("SELECT INTO OUTFILE".to_string());
        }
    }
    by_list
}
