use crate::Diagnostic;
use std::path::{Path, PathBuf};

/// A directive is kept raw; typing and validation are the job of `resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    pub key: String,
    pub value: String,
    /// 1-based line in the file `file`
    pub line: u32,
    /// The file the directive was read from — `resolve` rewrites it into `Origin`,
    /// so the UI can also say where the value came from.
    pub file: PathBuf,
}

/// Notes the user leaves in comments inside a `Host` block. Only **indented**
/// comments are recognised (`#username`, `#password`), because a comment in
/// column 0 belongs to the file, not to the host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostHints {
    pub username: Option<String>,
    pub password: Option<String>,
    pub notes: Vec<String>,
}

/// Whether a `Host` pattern names a **session** rather than a pattern.
///
/// ## Why this lives here and not in the command line
///
/// `~/.ssh/config` carries three kinds of `Host` line that are **not** hosts a
/// person can connect to:
///
/// * `*` — the catch-all nearly every config ends with;
/// * `web-*`, `db-?` — globs;
/// * `!*.internal` — a **negation**, which excludes rather than adds, and whose
///   text is not an alias at all.
///
/// Both `emt hosts` and the window's session tree need this rule, and they
/// need it to be the **same** rule: a tree offering a row the CLI refuses to list
/// is a window that sends somebody to a session which cannot exist.
///
/// It lived in the CLI as `cmd_hosts::is_concrete_alias`. It is here now, and
/// `emuterra-ui` **cannot** call it — the window's library must not depend on the
/// config parser (`emuterra-ui/Cargo.toml`) — so the front-end that *has* the
/// config filters with this, and the tree keeps a strictly narrower check of its
/// own as a safety net. See `chrome::session_tree`.
pub fn is_concrete_alias(pattern: &str) -> bool {
    let pattern = pattern.trim();
    !pattern.is_empty() && !pattern.starts_with('!') && !pattern.contains(['*', '?'])
}

/// The blocks of a config, **one alias at a time**.
///
/// ## Why the blocks of one alias are gathered
///
/// Because OpenSSH **merges** the blocks that name the same alias: `Host wsl`
/// twice in one file is **one** host, and the **first obtained** value wins.
/// A listing that walks the blocks one by one therefore shows the same host
/// twice — and a tree that shows it twice says there are two hosts where there
/// is one.
///
/// The result is the alias and **every** block that names it, in the order of
/// the aliases' **first** blocks: the first block is where the host is
/// **placed**, and the first block that names an attribute is where that
/// attribute's **value** comes from.
///
/// ## Why the rule lives **here**
///
/// Because it is the config's own rule, and the shared host browser
/// (`emuterra-session`) and the command line's `hosts` listing both have to
/// follow it. Two copies of it are two answers to "how many hosts does this
/// config have".
pub fn blocks_by_alias(blocks: &[HostBlock]) -> Vec<(String, Vec<&HostBlock>)> {
    let mut out: Vec<(String, Vec<&HostBlock>)> = Vec::new();
    for block in blocks {
        for pattern in &block.patterns {
            if !is_concrete_alias(pattern) {
                continue;
            }
            match out.iter_mut().find(|(alias, _)| alias == pattern) {
                Some((_, gathered)) => gathered.push(block),
                None => out.push((pattern.clone(), vec![block])),
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostBlock {
    pub patterns: Vec<String>,
    pub directives: Vec<Directive>,
    pub hints: HostHints,
    pub start_line: u32,
    /// The file the **`Host` line** is in — the *included* file when the block
    /// came from an `Include`.
    ///
    /// ## Why the block needed it and the directives did not
    ///
    /// A directive already carried its file, so a block's file could be guessed
    /// from its first directive — and the guess is **wrong** for a block with no
    /// directive at all, and wrong in a way that matters: `~/.ssh/config` that
    /// `Include`s seven files has most of its hosts in the included ones, and a
    /// program that says "this host is in `~/.ssh/config`" when it is in
    /// `~/.ssh/acme` sends the reader to the wrong file.
    ///
    /// The `Host` line is the one line of the block that is **not** a directive,
    /// so it is the one line whose file had to be carried along. `Item::HostBegin`
    /// already had the field; this is where it lands.
    pub file: PathBuf,
    /// The file-level group this host sits under, from the column-0 comments
    /// above it. `None` for a host above the first header, which is a real
    /// configuration and not an error.
    pub group: Option<crate::groups::GroupPath>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchCondition {
    pub kind: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchBlock {
    pub conditions: Vec<MatchCondition>,
    pub directives: Vec<Directive>,
    pub is_final: bool,
}

/// One item of the **stream**.
///
/// The stream is the only source of truth about the order. Three parallel arrays
/// (`hosts`, `matches`, `includes`) were three separate truths and precisely
/// therefore the order in the file could get lost: `IncludeLoader::load_file`
/// added the included blocks at the **end**, so the order in `hosts` was the
/// order of the files only by accident.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A directive in a `Host`/`Match` block or in the header of the file.
    ///
    /// `key == "Include"` is **unresolved** — `resolve` (or `scan_all`) resolves
    /// it, in the place where it stands and with the alias context that is by
    /// then already known.
    Dir(Directive),
    /// A **column-0** comment: the file's own structure, not a host's hint.
    ///
    /// `HostHints` collects the indented ones because `#username`/`#password`
    /// inside a `Host` block carry user data. A comment in column 0 carries none,
    /// and this variant is why: it says what the comment *is* instead of throwing
    /// it away, and `groups::is_group_header` decides whether it opens a group.
    GroupComment {
        text: String,
        line: u32,
        /// Present because every variant carries it: `Item::file()` is how
        /// `Origin` and the cycle guards find the path, and a variant without
        /// one would answer them with nothing.
        file: PathBuf,
    },
    /// Opens a `Host` section. `hints` carries the notes from the indented
    /// comments between this line and the next block opening — they must live
    /// there because `HostBlock` is derived from the stream and must not have a
    /// second source.
    HostBegin {
        patterns: Vec<String>,
        hints: HostHints,
        line: u32,
        file: PathBuf,
    },
    /// Opens a `Match` section. The section lasts until `MatchEnd`, until the
    /// next `Host`/`Match` line, or until the end of the file — `ssh_config(5)`
    /// has no explicit end of a block.
    ///
    /// An empty `conditions` means a bare `Match` (a line without arguments),
    /// which per `ssh_config(5)` holds for all aliases; the conditions are
    /// evaluated by `resolve` (`match_applies`), not by the parser.
    MatchBegin {
        conditions: Vec<MatchCondition>,
        is_final: bool,
        line: u32,
        file: PathBuf,
    },
    /// Closes a `Match` section: either the next `Host`/`Match` line, or the end
    /// of the file (the last section in a file has no `MatchEnd` in the text
    /// itself).
    MatchEnd { line: u32, file: PathBuf },
}

impl Item {
    /// The file the item comes from — `Origin` and the cycle guards work through
    /// this, without a second source of the path.
    pub fn file(&self) -> &Path {
        match self {
            Item::Dir(d) => &d.file,
            Item::HostBegin { file, .. } | Item::MatchEnd { file, .. } => file,
            Item::MatchBegin { file, .. } => file,
            // A group comment belongs to the file, so it answers with the file
            // the parse was told about rather than a line of its own.
            Item::GroupComment { file, .. } => file,
        }
    }
}

/// The only source of truth about the order: the **stream**, not parallel vectors.
///
/// `hosts` and `matches` are gone as fields; `host_blocks()` and `match_blocks()`
/// derive them, so they cannot differ from the stream. `Include` stays `Item::Dir`
/// and is resolved in `resolve`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedConfig {
    pub stream: Vec<Item>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ParsedConfig {
    /// `Host` blocks in the order of the stream. Directives of a `Match` section
    /// enter **neither** of them here: a section is not a `Host` block
    /// (`ssh_config(5)`).
    pub fn host_blocks(&self) -> Vec<HostBlock> {
        let mut out: Vec<HostBlock> = Vec::new();
        let mut in_host = false;
        for item in &self.stream {
            match item {
                // No directive, no host, no hint: a group comment is structure,
                // and the walk reads it from the stream rather than from here.
                Item::GroupComment { .. } => {}
                Item::HostBegin {
                    patterns,
                    hints,
                    line,
                    file,
                } => {
                    out.push(HostBlock {
                        patterns: patterns.clone(),
                        directives: Vec::new(),
                        hints: hints.clone(),
                        start_line: *line,
                        file: file.clone(),
                        group: None,
                    });
                    in_host = true;
                }
                Item::Dir(d) => {
                    if in_host {
                        if let Some(b) = out.last_mut() {
                            b.directives.push(d.clone());
                        }
                    }
                }
                Item::MatchBegin { .. } | Item::MatchEnd { .. } => in_host = false,
            }
        }
        out
    }

    /// `Match` sections in the order of the stream. The leading lines of the file
    /// (`Dir` before the first block) are part of no section.
    pub fn match_blocks(&self) -> Vec<MatchBlock> {
        let mut out: Vec<MatchBlock> = Vec::new();
        let mut in_match = false;
        for item in &self.stream {
            match item {
                Item::GroupComment { .. } => {}
                Item::MatchBegin {
                    conditions,
                    is_final,
                    ..
                } => {
                    out.push(MatchBlock {
                        conditions: conditions.clone(),
                        directives: Vec::new(),
                        is_final: *is_final,
                    });
                    in_match = true;
                }
                Item::Dir(d) => {
                    if in_match {
                        if let Some(b) = out.last_mut() {
                            b.directives.push(d.clone());
                        }
                    }
                }
                Item::HostBegin { .. } | Item::MatchEnd { .. } => in_match = false,
            }
        }
        out
    }

    /// The file the stream was read from.
    ///
    /// Not a separate field, because there would then be two sources of truth
    /// about where the config comes from; every item of the stream carries its
    /// own `file`, so the main file is read from the first item. An empty stream
    /// (an empty file) has nothing to return — and it cannot have an `Include`,
    /// so a cycle is not possible.
    pub fn source(&self) -> Option<&Path> {
        self.stream.first().map(Item::file)
    }
}

pub const KNOWN_DIRECTIVES: &[&str] = &[
    "Host",
    "Match",
    "Include",
    "HostName",
    "User",
    "Port",
    "IdentityFile",
    "IdentitiesOnly",
    "IdentityAgent",
    "AddKeysToAgent",
    "CertificateFile",
    "PubkeyAuthentication",
    "PasswordAuthentication",
    "KbdInteractiveAuthentication",
    "PreferredAuthentications",
    "NumberOfPasswordPrompts",
    "ForwardAgent",
    "ForwardX11",
    "ForwardX11Trusted",
    "ExitOnForwardFailure",
    "ClearAllForwardings",
    "LocalForward",
    "RemoteForward",
    "DynamicForward",
    "GatewayPorts",
    "PermitLocalCommand",
    "LocalCommand",
    "ProxyJump",
    "ProxyCommand",
    "CanonicalizeHostname",
    "CanonicalDomains",
    "Compression",
    "TCPKeepAlive",
    "ServerAliveInterval",
    "ServerAliveCountMax",
    "ConnectTimeout",
    "ConnectionAttempts",
    "StrictHostKeyChecking",
    "UserKnownHostsFile",
    "GlobalKnownHostsFile",
    "HostKeyAlgorithms",
    "HostKeyAlias",
    "CheckHostIP",
    "UpdateHostKeys",
    "HashKnownHosts",
    "KexAlgorithms",
    "Ciphers",
    "MACs",
    "PubkeyAcceptedAlgorithms",
    "HostbasedAuthentication",
    "GSSAPIAuthentication",
    "GSSAPIDelegateCredentials",
    "KbdInteractiveDevices",
    "LogLevel",
    "Debug",
    "ControlMaster",
    "ControlPath",
    "ControlPersist",
    "IPQoS",
    "RekeyLimit",
    "EscapeChar",
    "SetEnv",
];

pub fn known_directive(name: &str) -> bool {
    KNOWN_DIRECTIVES
        .iter()
        .any(|k| k.eq_ignore_ascii_case(name))
}

/// One directive, as it is written on a `-o` command line.
///
/// ## Why the command line is read **here**
///
/// A `-o` option is a **config line** that happens to arrive on the command
/// line: `ssh -o Port=2222` is the same directive as the line `Port 2222` of a
/// file, and it has to be read by the **same** code — the lexer and the
/// key/value split — or the two would drift. A second, hand-written splitter
/// for the command line is a second answer to "what does `-o Port=2222` mean",
/// and the two answers would differ on exactly the forms nobody tested
/// (`Port = 2222`, a quoted value, a value with a space in it).
///
/// ## The three shapes are one directive
///
/// `Port=2222`, `Port 2222` and `Port = 2222` are the same option, and the
/// test `a_dash_o_with_an_equals_and_with_a_space_are_the_same` says so — the
/// **resolution** is compared, not only the parse, because a parser that
/// answered the same for two spellings and a resolver that read them
/// differently would be two bugs in two places.
///
/// ## What is refused, and what the message says
///
/// * a directive this build does not know — the error **names** it, because
///   "bad configuration option" (what OpenSSH says) sends the reader to the
///   manual instead of to the word they typed;
/// * a directive with no value — every directive of `ssh_config(5)` takes one;
/// * an empty option.
///
/// ## What is **not** refused here
///
/// The *value* is not checked against the directive: `Port` takes a number and
/// `StrictHostKeyChecking` takes one of four words, and the resolver is where
/// those values are read (and where a bad one becomes a `BadValue`
/// diagnostic). This function answers "is this a directive, and what is its
/// value" — the question the command line can be refused for.
pub fn parse_dash_o(text: &str) -> Result<(String, String), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("the option is empty".to_string());
    }
    // The **same** lexer the file is read with, so a quoted value and a value
    // with a space in it are read the same way here as there.
    let lexed = crate::lexer::lex(trimmed);
    let mut items: Vec<Word> = Vec::new();
    // One option is one line: a second line is not part of this option.
    if let Some(line) = lexed.lines.first() {
        for token in &line.tokens {
            match token {
                crate::lexer::Token::Word(word) => items.push(Word {
                    text: word.clone(),
                    quoted: false,
                }),
                crate::lexer::Token::Quoted(word) => items.push(Word {
                    text: word.clone(),
                    quoted: true,
                }),
                _ => {}
            }
        }
    }
    let Some((key, value_parts)) = split_key_value(&items) else {
        return Err("the option names no directive".to_string());
    };
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("the option names no directive".to_string());
    }
    // The value is the rest of the option, joined with single spaces — the
    // same rule the file's parser uses (`value_of`).
    let value = value_of(&value_parts);
    if value.is_empty() {
        return Err(format!("`{key}` has no value"));
    }
    if !known_directive(&key) {
        return Err(format!("`{key}` is not a directive this build knows"));
    }
    Ok((key, value))
}

/// Parses OpenSSH configuration text into a **stream**. Never panics: a bad line
/// gives a `Diagnostic` and parsing continues with the next line.
///
/// The rules that differ from a "naive" reading, all from `ssh_config(5)`:
/// - `Port 22`, `Port = 22` and `Port=22` give the same result;
/// - a comment in column 0 belongs to the file, an indented comment inside a
///   `Host` block becomes a hint (`#username`, `#password`) or a note;
/// - the first `Match` block must contain `all` (or unconditionally take over the
///   section), otherwise it is not applied and is reported;
/// - an unknown directive is a warning, not an error that stops parsing;
/// - **a directive outside a block is not an error**: the header of the file is a
///   global part of the config and OpenSSH applies it, so it is kept as
///   `Item::Dir` and activated in `resolve`.
pub fn parse(src: &str, file: &Path) -> ParsedConfig {
    let lexed = crate::lexer::lex(src);
    let mut cfg = ParsedConfig::default();
    cfg.diagnostics.extend(lexed.diagnostics);

    let mut host_item: Option<usize> = None;
    let mut in_match = false;

    for line in &lexed.lines {
        let mut items: Vec<Word> = Vec::new();
        let mut comment: Option<String> = None;

        for tok in &line.tokens {
            match tok {
                crate::lexer::Token::Word(w) => items.push(Word {
                    text: w.clone(),
                    quoted: false,
                }),
                crate::lexer::Token::Quoted(w) => items.push(Word {
                    text: w.clone(),
                    quoted: true,
                }),
                crate::lexer::Token::Comment(c) => comment = Some(c.clone()),
                crate::lexer::Token::Eq | crate::lexer::Token::Eol => {}
            }
        }

        // An indented comment inside a block carries a hint; a comment in column
        // 0 is the file's structure.
        //
        // `LexedLine::indented` already says which one this is, so nothing has to
        // change in the lexer — an earlier version of this carried the position on
        // `Token::Comment` itself, which meant changing a public enum and four
        // match sites to say what a field on the line had been saying all along.
        if items.is_empty() {
            match (line.indented, comment.as_ref()) {
                (false, Some(text)) => cfg.stream.push(Item::GroupComment {
                    // **Raw**, hashes included: `##` is how the file says "one
                    // level deeper", and the lexer trimmed the `#` away before
                    // this saw the text. An earlier version stored the trimmed
                    // text, which made every header look like a `#` and turned
                    // `## STORAGE` into a sibling of `# INFRASTRUCTURE`.
                    text: format!("#{text}"),
                    line: line.no,
                    file: file.to_path_buf(),
                }),
                (true, Some(text)) => record_hint(&mut cfg.stream, host_item, text),
                _ => {}
            }
            continue;
        }
        // A trailing comment on a line with a directive is **not** a reason to
        // discard the directive. `ssh_config(5)` does not require indentation, so
        // `Port 2200 # an explanation` in column 0 is the same as the indented
        // `    Port 2200 # an explanation`; an earlier special case threw such a
        // line out of the stream and reported `UnsupportedMatch`, that is, it
        // claimed the problem was in the `Match` section that line does not
        // mention. The same fate awaits the indented line (the comment is written
        // nowhere), so the difference between the two styles reduces to a
        // difference in the outcome — and there must not be one.

        let Some((key, value_parts)) = split_key_value(&items) else {
            continue;
        };
        if value_parts.iter().all(|v| v.text.is_empty()) && key.is_empty() {
            continue;
        }

        let key_lower = key.to_ascii_lowercase();
        match key_lower.as_str() {
            "host" => {
                if in_match {
                    cfg.stream.push(Item::MatchEnd {
                        line: line.no,
                        file: file.to_path_buf(),
                    });
                    in_match = false;
                }
                let patterns: Vec<String> = value_parts
                    .into_iter()
                    .filter(|p| !p.text.is_empty())
                    .map(|p| p.text)
                    .collect();
                if patterns.is_empty() {
                    cfg.diagnostics.push(Diagnostic::EmptyPattern {
                        file: file.to_path_buf(),
                        line: line.no,
                    });
                    continue;
                }
                cfg.stream.push(Item::HostBegin {
                    patterns,
                    hints: HostHints::default(),
                    line: line.no,
                    file: file.to_path_buf(),
                });
                host_item = Some(cfg.stream.len() - 1);
            }
            "match" => {
                if in_match {
                    cfg.stream.push(Item::MatchEnd {
                        line: line.no,
                        file: file.to_path_buf(),
                    });
                }
                in_match = true;
                host_item = None;
                // Empty tokens are not arguments. `Match=` and `Match` have no
                // difference, just as `Port=` and `Port` have no difference
                // (`three_forms_of_assignment_are_equivalent`). Without this
                // filter `is_bare` would be false for `Match=`: `split_key_value`
                // gives `[""]` there, and not `[]`, so the section would fall into
                // the "inert" branch and the message would end with a space.
                let args: Vec<String> = value_parts
                    .into_iter()
                    .filter(|v| !v.text.is_empty())
                    .map(|v| v.text)
                    .collect();
                let block = parse_match(&args);
                // `UnsupportedMatch` means **exactly one** thing: the parser
                // recognised the criterion and `resolve::match_applies` does not
                // evaluate it. The difference between those two lists is the only
                // reason for the report — everything else is a line
                // `ssh_config(5)` allows and that our walk understands just like
                // the real `ssh`.
                //
                // A different rule stood here before ("a section before
                // `Match all` is unavailable", the `match_armed` state) which
                // **does not exist**, neither in `ssh_config(5)` nor in the real
                // `ssh`: `ssh -G` on this machine applies the section even
                // without a `Match all` above
                //
                // ```text
                // $ printf 'Match host web\n    Compression yes\n' > mA.conf
                // $ ssh -G -F mA.conf web | grep -i '^compression'
                // compression yes
                // ```
                //
                // The consequence was a message that claimed the condition is
                // ignored, for a section whose value `emt show` was reading
                // out of that very section at the same moment. Two commands, two
                // answers, and neither could be right.
                for c in &block.conditions {
                    if !crate::resolve::criterion_is_evaluated(&c.kind) {
                        cfg.diagnostics.push(Diagnostic::UnsupportedMatch {
                            file: file.to_path_buf(),
                            line: line.no,
                            condition: c.kind.clone(),
                        });
                    }
                }
                cfg.stream.push(Item::MatchBegin {
                    conditions: block.conditions,
                    is_final: block.is_final,
                    line: line.no,
                    file: file.to_path_buf(),
                });
            }
            _ => {
                if !known_directive(&key) {
                    cfg.diagnostics.push(Diagnostic::UnknownDirective {
                        file: file.to_path_buf(),
                        line: line.no,
                        name: key.clone(),
                    });
                }
                // `Include` stays unresolved here on purpose: `resolve` resolves
                // it with the alias context.
                cfg.stream.push(Item::Dir(Directive {
                    key,
                    value: value_of(&value_parts),
                    line: line.no,
                    file: file.to_path_buf(),
                }));
            }
        }
    }

    // The last `Match` section in the file has no `MatchEnd` in the text; without
    // this item it would stay active for all `Item`s that somebody later inserts
    // into the stream (contributed by `IncludeLoader::expand`).
    if in_match {
        let line = lexed.lines.last().map(|l| l.no).unwrap_or(0);
        cfg.stream.push(Item::MatchEnd {
            line,
            file: file.to_path_buf(),
        });
    }

    cfg
}

/// An indented comment inside a `Host` block carries a hint. It is written **into
/// `stream`**, not into a separate container: `host_blocks()` derives it from
/// there, so a second source would know that the hints differ.
fn record_hint(stream: &mut [Item], host_item: Option<usize>, text: &str) {
    let Some(idx) = host_item else { return };
    let Some(Item::HostBegin { hints, .. }) = stream.get_mut(idx) else {
        return;
    };
    let (kind, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let rest = rest.trim().to_string();
    match kind.to_ascii_lowercase().as_str() {
        "username" if !rest.is_empty() => hints.username = Some(rest),
        "password" if !rest.is_empty() => hints.password = Some(rest),
        _ => hints.notes.push(text.to_string()),
    }
}

fn parse_match(parts: &[String]) -> MatchBlock {
    let mut conditions = Vec::new();
    let mut is_final = false;
    let mut i = 0;
    while i < parts.len() {
        let (word, embedded) = split_criterion(&parts[i]);
        if word == "final" {
            is_final = true;
            i += 1;
            continue;
        }
        if is_condition_keyword(&word) {
            let mut values = embedded;
            i += 1;
            while i < parts.len() {
                let (k, v) = split_criterion(&parts[i]);
                if is_condition_keyword(&k) {
                    break;
                }
                values.push(parts[i].clone());
                values.extend(v);
                i += 1;
            }
            conditions.push(MatchCondition { kind: word, values });
            continue;
        }
        // A word that is not a criterion. The value that came with it (the `=`
        // form) goes into `values` so that `match_blocks()` does not swallow it.
        conditions.push(MatchCondition {
            kind: word,
            values: embedded,
        });
        i += 1;
    }
    MatchBlock {
        conditions,
        directives: Vec::new(),
        is_final,
    }
}

/// One argument of a `Match` line split into the criterion and its value.
///
/// `ssh_config(5)`: "Each criterion has the form keyword=pattern (or keyword
/// pattern)". The `=` character is therefore **part of the criterion**, and not an
/// assignment sign as with `Port 22` — and that is where one silent bug was:
/// `Match host=10.0.0.1` ended up as a criterion literally named
/// `host=10.0.0.1`, a criterion we do not evaluate, so the section was silently
/// unapplied while the real `ssh` (`ssh -G -F eq1.conf web` → `port 2200`) applied
/// it. The split is therefore part of reading the criterion, not of applying it.
///
/// An empty value (`Match host=`) is **not** kept as a value: `ssh_config(5)`
/// requires an argument for `host`, and the real `ssh` rejects such a line
/// ("missing argument for Match 'host'"), so an empty string here would create
/// `values = [""]` and a criterion that never matches anything.
fn split_criterion(part: &str) -> (String, Vec<String>) {
    match part.split_once('=') {
        Some((k, v)) if !v.is_empty() => (k.to_ascii_lowercase(), vec![v.to_string()]),
        Some((k, _)) => (k.to_ascii_lowercase(), Vec::new()),
        None => (part.to_ascii_lowercase(), Vec::new()),
    }
}

/// The criteria that `ssh_config(5)` acknowledges in a `Match` line.
///
/// Why the list must be complete and not "enough for what we evaluate":
/// `parse_match` groups the arguments **by these keys**, so a criterion missing
/// here does not get its value — instead the value becomes a separate
/// "criterion". `Match tag foo` would be split into `tag` (with no value) and
/// `foo`, so the report would name `foo` as well, and `foo` is not a criterion
/// but the value the user writes in the argument. The evaluation is the other list
/// (`resolve::EVALUATED_CRITERIA`) and the difference between them is what is
/// reported.
///
/// A note about `tag`: this `ssh` (OpenSSH_10.2p1) does not know it
/// (`ssh -G` → "Unsupported Match attribute tag", exit 255), even though
/// `ssh_config(5)` on the same machine lists it. The key is here so that the line
/// gets **one** clear report instead of two wrong ones.
///
/// `pub(crate)` because `resolve::tests` checks that this list and the arms of
/// `match_applies` do not diverge; the public API must not depend on how the
/// grouping is derived.
pub(crate) fn is_condition_keyword(word: &str) -> bool {
    matches!(
        word,
        "canonical"
            | "final"
            | "exec"
            | "localnetwork"
            | "user"
            | "localuser"
            | "host"
            | "originalhost"
            | "all"
            | "tag"
            | "command"
            | "sessiontype"
            | "version"
    )
}

/// Splits a line into a key and a value, tolerating `Port 22`, `Port = 22` and
/// `Port=22`.
/// A word of a line, and whether it was written in quotes.
///
/// The quoting is what tells the parser where the whitespace of a value
/// begins and ends: the whitespace **inside** quotes belongs to the value
/// (`ssh_config(5)` and the real `ssh` use the quoted text as it was
/// written), and the whitespace outside does not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    text: String,
    quoted: bool,
}

/// The value of a directive, as the words of the line give it.
///
/// The words are joined with single spaces — the rule the file's parser has
/// always used — and the whitespace at the two ends is trimmed **only** when
/// the word at that end was not written in quotes. A quoted value keeps its
/// spaces: `IdentityFile "C:\keys\id "` names a file whose name ends with a
/// space, and trimming it would name another file.
fn value_of(parts: &[Word]) -> String {
    let text = parts
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let first = parts.first();
    let last = parts.last();
    let mut value = text;
    if first.is_some_and(|part| !part.quoted) {
        value = value.trim_start().to_string();
    }
    if last.is_some_and(|part| !part.quoted) {
        value = value.trim_end().to_string();
    }
    value
}

fn split_key_value(items: &[Word]) -> Option<(String, Vec<Word>)> {
    let first = items.first()?.clone();
    if let Some((k, v)) = first.text.split_once('=') {
        let mut out: Vec<Word> = vec![Word {
            text: v.to_string(),
            quoted: false,
        }];
        out.extend(items[1..].iter().cloned());
        return Some((k.to_string(), out));
    }
    Some((first.text, items[1..].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixture is read **absolutely**, from `CARGO_MANIFEST_DIR` — never
    /// relatively.
    ///
    /// The relative path `tests/fixtures/…` worked only because `cargo test` sets
    /// the working directory to the package root; that is an **assumption which
    /// is not checked on other platforms**. Proof — the real Windows binary, run
    /// from `C:\temp\w1` (8 tests, `exit=101`):
    ///
    /// ```text
    /// fixture: Os { code: 3, kind: NotFound, message: "The system cannot find the path specified." }
    /// ```
    ///
    /// `CARGO_MANIFEST_DIR` is baked in at compile time, so there is no dependency
    /// on the working directory any more. The failure on a relative path exists
    /// only for one case, and **not** because relative was good: a binary linked
    /// from WSL carries a Linux path inside that Windows cannot read, so it then
    /// reads under the working directory. The path that is tried goes into the
    /// error message — the wrong place is not guessed silently.
    fn fixture(name: &str) -> String {
        let absolute = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        let relative = format!("tests/fixtures/{name}");
        std::fs::read_to_string(&absolute).unwrap_or_else(|e| {
            std::fs::read_to_string(&relative).unwrap_or_else(|e2| {
                panic!("fixture `{name}` was not read: {absolute} ({e}); {relative} ({e2})")
            })
        })
    }

    fn p(src: &str) -> ParsedConfig {
        parse(src, Path::new("t.conf"))
    }

    /// A **quoted** value keeps the spaces at its edges.
    ///
    /// `ssh_config(5)` and the real `ssh` use the quoted text as it was
    /// written, so `IdentityFile "C:\keys\id "` names a file whose name ends
    /// with a space. The value used to be trimmed, and the trim named another
    /// file — one that was not the one the person wrote.
    #[test]
    fn a_quoted_value_keeps_the_spaces_at_its_edges() {
        let c = p("Host x\n    IdentityFile \"/keys/id \"\n");
        let blocks = c.host_blocks();
        let identity = blocks[0]
            .directives
            .iter()
            .find(|directive| directive.key.eq_ignore_ascii_case("IdentityFile"))
            .expect("the directive is there");
        assert_eq!(identity.value, "/keys/id ");
    }

    /// An **unquoted** value is trimmed as before: the whitespace around it
    /// is the file's, not the value's.
    #[test]
    fn an_unquoted_value_is_trimmed() {
        let c = p("Host x\n    IdentityFile /keys/id\n");
        let blocks = c.host_blocks();
        let identity = blocks[0]
            .directives
            .iter()
            .find(|directive| directive.key.eq_ignore_ascii_case("IdentityFile"))
            .expect("the directive is there");
        assert_eq!(identity.value, "/keys/id");
    }

    /// The `=` form keeps the same rule: the space after the `=` is the
    /// file's, the space inside the quotes is the value's.
    #[test]
    fn the_equals_form_keeps_the_quoted_spaces() {
        let c = p("Host x\n    IdentityFile= \"/keys/id \"\n");
        let blocks = c.host_blocks();
        let identity = blocks[0]
            .directives
            .iter()
            .find(|directive| directive.key.eq_ignore_ascii_case("IdentityFile"))
            .expect("the directive is there");
        assert_eq!(identity.value, "/keys/id ");
    }

    #[test]
    fn parses_simple_host_block() {
        let c = p(&fixture("simple.conf"));
        let h = c.host_blocks();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].patterns, ["alpha"]);
        assert_eq!(h[0].directives.len(), 2);
    }

    #[test]
    fn collects_hints_from_indented_comments() {
        let c = p(&fixture("simple.conf"));
        let h = c.host_blocks();
        assert_eq!(h[0].hints.username.as_deref(), Some("deploy"));
        assert_eq!(h[0].hints.password.as_deref(), Some("correct-horse"));
    }

    #[test]
    fn column_zero_comment_does_not_become_hint() {
        let c = p(&fixture("simple.conf"));
        let h = c.host_blocks();
        assert!(
            h[0].hints.notes.is_empty(),
            "a comment in column 0 does not belong to the host"
        );
    }

    #[test]
    fn unknown_directive_is_diagnostic_but_block_survives() {
        let c = p(&fixture("broken.conf"));
        assert!(c.diagnostics.iter().any(
            |d| matches!(d, Diagnostic::UnknownDirective { name, .. } if name == "NonsenseDirective")
        ));
        assert_eq!(c.host_blocks().len(), 1);
    }

    #[test]
    fn unterminated_quote_does_not_swallow_following_directives() {
        let c = p(&fixture("broken.conf"));
        let h = c.host_blocks();
        let keys: Vec<_> = h[0].directives.iter().map(|d| d.key.as_str()).collect();
        assert!(
            keys.contains(&"HostName"),
            "a line after the broken quote is still parsed"
        );
    }

    #[test]
    fn host_without_patterns_is_diagnostic() {
        let c = p(&fixture("empty_host.conf"));
        assert!(c
            .diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::EmptyPattern { .. })));
    }

    #[test]
    fn keeps_both_duplicate_keys_in_order() {
        let c = p(&fixture("duplicate_key.conf"));
        assert_eq!(
            c.host_blocks()[0]
                .directives
                .iter()
                .filter(|d| d.key == "Port")
                .count(),
            2
        );
    }

    #[test]
    fn parses_match_conditions_and_final() {
        let c = p(&fixture("match_blocks.conf"));
        let m = c.match_blocks();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].conditions[0].kind, "host");
        assert_eq!(m[0].conditions[0].values, ["beta", "gamma"]);
        assert!(m[1].is_final);
    }

    #[test]
    fn value_may_be_empty() {
        let c = p("Host x\n    IdentityFile\n");
        assert_eq!(c.host_blocks()[0].directives[0].value, "");
    }

    #[test]
    fn three_forms_of_assignment_are_equivalent() {
        for src in [
            "Host x\n    Port 22\n",
            "Host x\n    Port = 22\n",
            "Host x\n    Port=22\n",
        ] {
            let c = p(src);
            assert_eq!(c.host_blocks()[0].directives[0].key, "Port", "src: {src:?}");
            assert_eq!(c.host_blocks()[0].directives[0].value, "22", "src: {src:?}");
        }
    }

    #[test]
    fn multiple_patterns_on_one_host_line() {
        let c = p("Host a b *.example\n    User u\n");
        assert_eq!(c.host_blocks()[0].patterns, ["a", "b", "*.example"]);
    }

    #[test]
    fn supported_match_conditions_are_not_reported_as_unsupported() {
        // `Match all` activates the section; `host` is a supported condition
        let c = p(
            "Host a\n    User u\n\nMatch all\n    Port 2200\n\nMatch host b\n    Compression yes\n",
        );
        assert!(
            !c.diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
            "supported conditions must not be reported as UnsupportedMatch: {:?}",
            c.diagnostics
        );
    }

    /// FIX-4: there is no rule "the first `Match` must be `all` or bare".
    ///
    /// The parser earlier kept a `match_armed` state and every conditional
    /// `Match` before the first `Match all` was reported as inert. The rule does
    /// not exist neither in `ssh_config(5)` nor in the real `ssh` — measured on
    /// this machine:
    ///
    /// ```text
    /// $ printf 'Match host web\n    Compression yes\n' > mA.conf
    /// $ ssh -G -F mA.conf web | grep -i '^compression'
    /// compression yes
    /// ```
    ///
    /// So the section **holds**, and the report claimed the condition was
    /// ignored. This test is a pin in the opposite direction from the previous one
    /// (`match_block_before_match_all_is_inert_and_reported_once`): the parser must
    /// not even think of such a rule.
    #[test]
    fn a_conditional_match_above_match_all_is_not_reported() {
        let c = p("Match host beta gamma\n    Port 2200\n");
        assert!(
            !c.diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
            "`host` is a criterion we evaluate, and a section without a `Match all` above it \
             is applied (`ssh -G` on mA.conf); there is nothing to report: {:?}",
            c.diagnostics
        );
    }

    /// H1-1: the text that carries `UnsupportedMatch` must be **English**.
    ///
    /// The limit is right here because a user who does not read Serbian must be
    /// able to act on a diagnostic, and a diagnostic they cannot read is the same
    /// as not having one.
    ///
    /// The check is **two steps, deliberately**: `is_ascii()` fails when a
    /// diacritic comes back into the message, and the `NEEDLE` check fails even
    /// for Serbian without diacritics. `is_ascii()` alone was not enough here —
    /// the reported error was the bare needle followed by an English word, which
    /// is pure ASCII, so the test would have been green on exactly the bug that
    /// was reported. That is why the claim is not only "there is no Serbian", but
    /// also which concrete word must not come back.
    ///
    /// `NEEDLE` is the one Serbian word in the production source that is **data
    /// and not prose**. The language rule
    /// (`crates/emuterra-secrets/tests/language.rs`) would otherwise report this
    /// file, and the marker on that line is what tells it the difference.
    #[test]
    fn the_match_diagnostic_is_in_english() {
        let c = p("Match user root\n    Port 2200\n");
        let condition = c
            .diagnostics
            .iter()
            .find_map(|d| match d {
                Diagnostic::UnsupportedMatch { condition, .. } => Some(condition.as_str()),
                _ => None,
            })
            .expect("`user` is not evaluated, so the section must be reported");

        // A word a diagnostic in this product must never carry: a message the
        // user reads is English. Spelled out on one line because the check is
        // meaningless without the word.
        const NEEDLE: &str = "nema";

        assert!(
            condition.is_ascii(),
            "text the user reads must be English (ASCII), got: {condition:?}"
        );
        assert!(
            !condition.contains(NEEDLE),
            "the Serbian word {NEEDLE:?} reached a message the user reads: {condition:?}"
        );
    }

    /// FIX-4: `condition` carries the **name of the criterion**, not a sentence.
    ///
    /// Were it the whole sentence for an inert section and the bare name (`exec`)
    /// for an unsupported criterion, one field would have two meanings: nobody
    /// except the author of the variant could assemble the message, and the
    /// `validate --json` output would depend on which branch the parser took.
    ///
    /// Here it is claimed that the field carries only the criterion; the
    /// **sentence** the user reads is assembled by `emt validate`
    /// (`cmd_validate.rs`), as is the message for every other kind of diagnostic.
    /// The parser does not assemble text — it knows what it read.
    #[test]
    fn condition_is_the_name_of_the_criterion_not_a_sentence() {
        let c = p("Match user root\n    Port 2200\n");
        let condition = c
            .diagnostics
            .iter()
            .find_map(|d| match d {
                Diagnostic::UnsupportedMatch { condition, .. } => Some(condition.as_str()),
                _ => None,
            })
            .expect("`user` is not evaluated, so the section must be reported");

        assert_eq!(
            condition, "user",
            "the field carries the criterion; the message is assembled by `validate`, as for \
             every other diagnostic"
        );
        assert!(
            !condition.contains(' '),
            "the criterion is a single word from the `Match` line, not a sentence: {condition:?}"
        );
    }

    /// No text that is printed to the user may end with whitespace.
    ///
    /// A trailing space is invisible in a diff and shows up in every
    /// output comparison the user scripts. The test goes through **all**
    /// degenerate shapes of a `Match` line, not through one: the cause of the
    /// earlier bug was a single format placeholder, not an empty argument —
    /// `Match=` gives a list with one empty string, not an empty list — so the same
    /// kind of bug can come back through any new shape of the line.
    #[test]
    fn the_match_diagnostic_has_no_trailing_whitespace() {
        // `Match=` is one word `Match=` for the lexer; `split_key_value` splits it
        // into the key `Match` and the value `[""]`. The other shapes are there for
        // comparison.
        for src in [
            "Match exec \"true\"\n    Port 2200\n",
            "Match exec=\n    Port 2200\n",
            "Match exec=\"\"\n    Port 2200\n",
            "Match all\n    Port 2200\n\nMatch user=\"\"\n    Port 2201\n",
        ] {
            let c = p(src);
            for d in &c.diagnostics {
                if let Diagnostic::UnsupportedMatch { condition, .. } = d {
                    assert_eq!(
                        condition,
                        condition.trim_end(),
                        "the text ends with whitespace for {src:?}: {condition:?}"
                    );
                }
            }
        }
    }

    /// FIX-4: the list of criteria the parser recognises is **the one from
    /// `ssh_config(5)`**.
    ///
    /// This is not a matter of style. `parse_match` groups the arguments by this
    /// `matches!` list, so a criterion missing here does not get its own value
    /// but instead that value is declared a new "criterion" — and the report then
    /// names something that is not a criterion. `tag`, `command`,
    /// `sessiontype` and `version` belong to it, as `man 5 ssh_config` lists them.
    ///
    /// The test is a table in both directions: a call to `is_condition_keyword`
    /// for every key would be enough, but it would **also pass** if somebody added
    /// a key that does not exist in the specification. Here the claim is in the
    /// opposite direction — the list must be exact, not just accidentally widened.
    #[test]
    fn the_criterion_list_matches_ssh_config_man() {
        const FROM_SSH_CONFIG_5: &[&str] = &[
            "canonical",
            "final",
            "exec",
            "localnetwork",
            "host",
            "originalhost",
            "tag",
            "command",
            "user",
            "localuser",
            "version",
            "sessiontype",
            // `all` is not a criterion but the single word that always passes
            // (`ssh_config(5)`: "or the single token all which always matches"),
            // but the parser must recognise it as a separate condition.
            "all",
        ];
        for k in FROM_SSH_CONFIG_5 {
            assert!(
                is_condition_keyword(k),
                "`{k}` is a criterion from `ssh_config(5)`; without it the parser turns its \
                 argument into a separate criterion"
            );
        }
        for k in ["nelase", "user2", "hosts", ""] {
            assert!(
                !is_condition_keyword(k),
                "`{k}` is not a criterion from `ssh_config(5)` and must not be treated as one"
            );
        }
    }

    /// The control pair for the previous test: the value of a criterion does not
    /// open an additional "criterion" in the stream.
    ///
    /// Without `tag` in the list of keys, `Match tag foo bar` gave two conditions
    /// — `tag` with no value and `foo`, so the report would name `foo` as well,
    /// and `foo` is not a criterion.
    #[test]
    fn a_criterion_value_does_not_become_a_separate_condition() {
        let c = p("Match tag foo bar\n    Port 2200\n");
        let blocks = c.match_blocks();
        let conditions: Vec<&str> = blocks
            .iter()
            .flat_map(|b| b.conditions.iter())
            .map(|k| k.kind.as_str())
            .collect();
        assert_eq!(
            conditions,
            ["tag"],
            "`tag foo bar` is one condition with two values"
        );
        assert_eq!(
            blocks[0].conditions[0].values,
            ["foo", "bar"],
            "both values go with `tag`"
        );
    }

    #[test]
    fn genuinely_unsupported_match_condition_is_named() {
        let c = p("Match all exec \"true\"\n    Port 2200\n");
        let names: Vec<&str> = c
            .diagnostics
            .iter()
            .filter_map(|d| match d {
                Diagnostic::UnsupportedMatch { condition, .. } => Some(condition.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["exec"], "`exec` really is not evaluated in v1");
    }

    /// FIX-4: every line with an unevaluated criterion gives **its own** report.
    ///
    /// The three degenerate shapes of the same line (`Match user root`,
    /// `Match user=root`, `Match user="root"`) are three lines in the file, so the
    /// user must see all three. A pin against collapsing them into one report that
    /// would silently consume two problems.
    #[test]
    fn every_line_with_an_unevaluated_criterion_gives_its_own_report() {
        let c = p("Match user root\nMatch user=root\nMatch user=\"root\"\n");
        let names: Vec<&str> = c
            .diagnostics
            .iter()
            .filter_map(|d| match d {
                Diagnostic::UnsupportedMatch { condition, .. } => Some(condition.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            ["user", "user", "user"],
            "three lines in the file, three reports — not one"
        );
    }

    #[test]
    fn empty_input_yields_empty_config() {
        assert_eq!(p(""), ParsedConfig::default());
    }

    #[test]
    fn line_numbers_survive_into_directives() {
        let c = p("Host x\n    Port 22\n    User u\n");
        assert_eq!(c.host_blocks()[0].directives[1].line, 3);
    }

    #[test]
    fn include_at_top_of_file_survives_as_unresolved_directive() {
        // the exact shape of the user's ~/.ssh/config; `Include` stays
        // `Item::Dir` because `resolve`, not the parser, resolves it
        let c = p("Include ~/.ssh/config.d/*\nHost x\n    User u\n");
        let include = c
            .stream
            .iter()
            .filter_map(|i| match i {
                Item::Dir(d) if d.key.eq_ignore_ascii_case("Include") => Some(d),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(include.len(), 1);
        assert_eq!(include[0].value, "~/.ssh/config.d/*");
    }

    #[test]
    fn include_inside_host_block_is_kept_in_that_block() {
        let c = p("Host x\n    Include extra.conf\n");
        assert_eq!(c.host_blocks()[0].directives[0].key, "Include");
    }

    #[test]
    fn include_inside_match_block_is_kept_in_that_block() {
        // The `Include` here is a directive of a `Match` block and must be kept.
        let c = p("Match all\n    Include extra.conf\n");
        assert_eq!(c.match_blocks()[0].directives[0].key, "Include");
    }

    #[test]
    fn the_stream_keeps_the_file_order_across_host_and_match() {
        let c = p("Match all\n    Port 2200\nHost x\n    Port 2222\n");
        let shapes: Vec<&'static str> = c
            .stream
            .iter()
            .map(|i| match i {
                Item::HostBegin { .. } => "host",
                Item::MatchBegin { .. } => "match",
                Item::MatchEnd { .. } => "match-end",
                Item::GroupComment { .. } => "group-comment",
                Item::Dir(_) => "dir",
            })
            .collect();
        // `MatchEnd` stands **before** the `Host` line that closes the section:
        // the section lasts up to that line and not past it (`resolve` would
        // otherwise be left without a block after `HostBegin`).
        assert_eq!(shapes, ["match", "dir", "match-end", "host", "dir"]);
    }

    #[test]
    fn match_section_ends_at_the_next_host_line() {
        let c = p("Match all\n    Port 2200\nHost x\n    User u\n");
        assert_eq!(c.match_blocks()[0].directives.len(), 1);
        assert_eq!(c.host_blocks()[0].directives[0].key, "User");
    }

    /// `MatchEnd` before `HostBegin` is **not** dead code, even though it looks
    /// that way: `HostBegin` right after it repeats the same reset, so the order
    /// `match-end, host` is unnoticeable — **except** when the `Host` line has no
    /// patterns (`Host =`, an error the parser reports as `EmptyPattern`). Then
    /// the parser does not push `HostBegin`, because there are no patterns, so
    /// that `MatchEnd` stays the **only** mark that closes the `Match` section.
    /// Without it the section would stay open until the end of the file and all
    /// the directives after the empty `Host` would belong to it.
    #[test]
    fn an_empty_host_line_still_closes_the_match_section() {
        let c = p("Match all\n    Port 2200\nHost =\n    Port 2222\n");
        assert!(
            c.diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::EmptyPattern { .. })),
            "the missing patterns are reported, not silently: {:?}",
            c.diagnostics
        );
        assert!(
            !c.stream.iter().any(|i| matches!(i, Item::HostBegin { .. })),
            "an empty `Host` opens no block"
        );
        assert_eq!(
            c.match_blocks()[0].directives.len(),
            1,
            "`Port 2222` is after the empty `Host`, not in the `Match` section"
        );
    }

    // =======================================================================
    // A trailing comment on a directive in **column 0**
    // =======================================================================
    //
    // `ssh_config(5)` does not require indentation: `Port 2200 # an explanation`
    // is a valid line as much as `    Port 2200 # an explanation`. The parser
    // treated a trailing comment on a non-indented line as "a file comment in
    // column 0" and **discarded the whole directive**, with an `UnsupportedMatch`
    // message — that is:
    //
    // * `Port` vanished silently (the link goes to the default 22), and
    // * the message blamed the `Match` section, which has nothing to do with the
    //   problem on that line.
    //
    // After the change the directive goes through like every other line; the
    // trailing comment is written nowhere (a comment on a line with a directive is
    // neither a hint nor a note — the indented line is in the same position), so
    // **there is nothing to report**.

    #[test]
    fn a_directive_in_column_0_with_a_trailing_comment_is_parsed() {
        let c = p("Host x\nPort 2200 # throwaway comment in column 0\n    User u\n");
        let h = c.host_blocks();
        assert_eq!(h.len(), 1, "the block stays whole");
        let keys: Vec<_> = h[0].directives.iter().map(|d| d.key.as_str()).collect();
        assert!(
            keys.contains(&"Port"),
            "a valid line must not be discarded because of a comment, got: {keys:?}"
        );
        let port = h[0].directives.iter().find(|d| d.key == "Port").unwrap();
        assert_eq!(port.value, "2200");
    }

    #[test]
    fn a_trailing_comment_in_column_0_is_not_a_match_section_error() {
        let c = p("Host x\nPort 2200 # throwaway comment in column 0\n");
        assert!(
            !c.diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
            "there is no `Match` section in this file, so there is no reason for `unsupported-match`: {:?}",
            c.diagnostics
        );
        assert!(
            c.diagnostics.is_empty(),
            "the line is valid, so there is nothing to report: {:?}",
            c.diagnostics
        );
    }

    /// A **pin**: an indented line with a trailing comment gives the same result
    /// as a non-indented one — the difference between them must no longer be a
    /// difference in the outcome.
    #[test]
    fn an_indented_directive_with_a_trailing_comment_has_the_same_outcome() {
        let indented = p("Host x\n    Port 2200 # comment\n");
        let column_zero = p("Host x\nPort 2200 # comment\n");
        let pairs = |c: &ParsedConfig| -> Vec<(String, String)> {
            let blocks = c.host_blocks();
            blocks[0]
                .directives
                .iter()
                .map(|d| (d.key.clone(), d.value.clone()))
                .collect()
        };
        assert_eq!(
            pairs(&indented),
            pairs(&column_zero),
            "the writing style must not change the result (`ssh_config(5)` does not require indentation)"
        );
    }

    #[test]
    fn directive_outside_any_block_is_kept_not_rejected() {
        // The header of the file is a global part of the config; the parser
        // earlier issued `BadValue` for such a directive (except `Include`) and
        // discarded it.
        let c = p("Compression yes\nHost x\n    User u\n");
        assert!(
            !c.diagnostics
                .iter()
                .any(|d| matches!(d, Diagnostic::BadValue { .. })),
            "a directive in the header is not an error: {:?}",
            c.diagnostics
        );
        assert!(
            c.stream
                .iter()
                .any(|i| matches!(i, Item::Dir(d) if d.key == "Compression")),
            "the directive stays in the stream"
        );
    }
}
