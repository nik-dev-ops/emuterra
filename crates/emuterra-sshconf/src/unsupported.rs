//! The directives this build does **not** honour, and the way to find them.
//!
//! ## The defect this exists for
//!
//! The parser knows `LocalCommand`, `PermitLocalCommand`, `ProxyCommand`,
//! `ControlMaster` and `ControlPath` — they are in
//! `parser::KNOWN_DIRECTIVES`, so the file parses and the lines are
//! **accepted without a diagnostic**. Four of them are read by nobody at
//! all, and the fifth (`ProxyCommand`) is read and **reported** and **never
//! acted on**: the connect path dials the target directly.
//!
//! So a drop-in `emt ssh` would do one thing its user believes it does
//! and it does not: connect **straight to the host** where the config says a
//! proxy command carries the connection. That is the same class of fault as
//! "the client accepts every inbound forwarded-tcpip
//! channel": **a directive the person believes is in force, silently not in
//! force.**
//!
//! ## The three forward directives are **not** here any more
//!
//! `LocalForward`, `RemoteForward` and `DynamicForward` used to be in this
//! table, and a host whose config carried one was refused **before the
//! dial**. They are **honoured** now: the resolution reads them
//! ([`crate::forwards`]) and the session's forwards run them
//! (`emuterra-core`'s `forwards` module). The scanner is still the **one**
//! rule for "does this line belong to this host" — the forwards are asked
//! the same question through [`UnsupportedScanner::applies`].
//!
//! ## The rule
//!
//! A directive this build does not honour is **refused with a sentence**,
//! never ignored in silence — and the refusal happens **before the dial**,
//! naming the directive and its `file:line`.
//!
//! ## Where the rules live, and who drives them
//!
//! The **rules** are here and only here:
//!
//! * [`UNSUPPORTED_DIRECTIVES`] — the table: the directive, the phase that
//!   builds it and the reason;
//! * [`UnsupportedScanner`] — the state machine that decides whether a
//!   directive **belongs to this host** and whether it is one of the table's.
//!
//! The scanner is driven by **two** callers, and that is deliberate: the
//! **resolution's** walk (which descends into the files the config
//! `Include`s) and the **pure** [`unsupported_for`] (which walks a parsed
//! config and reads no file at all). One implementation of the rules, two
//! drivers — a second implementation of "which directives belong to this
//! host" would be a second answer to one question.
//!
//! ## Why the table is a `const` here and not a setting
//!
//! The **phase** each directive names is prose, not a
//! number a program computes with.

use std::path::PathBuf;

use crate::parser::{Directive, ParsedConfig};
use crate::resolve::{host_matches, match_applies, COMMAND_LINE_SOURCE};

/// The version that builds the rest of the table.
pub const VERSION_TWO: &str = "v2";

/// One directive of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedSpec {
    /// The directive's name, as `ssh_config(5)` spells it.
    pub key: &'static str,
    /// What the directive would do, in a phrase that reads after "…: ".
    pub reason: &'static str,
    /// The phase (or the version) that builds it.
    pub phase: &'static str,
}

/// The directives this build does **not** honour.
///
/// The order here is the order the sentences are
/// printed in.
pub const UNSUPPORTED_DIRECTIVES: &[UnsupportedSpec] = &[
    UnsupportedSpec {
        key: "LocalCommand",
        reason: "a local command",
        phase: VERSION_TWO,
    },
    UnsupportedSpec {
        key: "PermitLocalCommand",
        reason: "a local command",
        phase: VERSION_TWO,
    },
    UnsupportedSpec {
        key: "ProxyCommand",
        reason: "a proxy command",
        phase: VERSION_TWO,
    },
];

/// The table's entry for a directive's name — `None` when this build honours
/// it (or when the name is not a directive at all).
///
/// The comparison is **case-insensitive**, because `ssh_config(5)` says
/// "Keywords are case insensitive" — and a table that answered for
/// `proxycommand` but not for `ProxyCommand` would be a table with a hole in
/// the middle of the alphabet.
pub fn spec_for(key: &str) -> Option<&'static UnsupportedSpec> {
    UNSUPPORTED_DIRECTIVES
        .iter()
        .find(|spec| spec.key.eq_ignore_ascii_case(key.trim()))
}

/// The authentication methods of `PreferredAuthentications` that this build
/// does **not** implement.
///
/// ## Why the table is here and not in the engine
///
/// Because the **config's** vocabulary is this crate's business: the names are
/// the ones `ssh_config(5)` spells, and the question "does this build have
/// that method?" has one answer — the table below — that the resolution, the
/// diagnostics and the command line all read. The engine's own list of the
/// methods it can try is `emuterra_sshcore::AuthMethodKind`'s, and the two
/// lists are complements: the three this build has, and the two it does not.
///
/// ## Why the two are not implemented
///
/// * **`gssapi-with-mic`** needs a system Kerberos library (GSSAPI on the Unix
///   side, SSPI on the Windows side). The build has no such library and must
///   not grow one.
/// * **`hostbased`** is a method the SSH stack cannot send: `russh` 0.64.1's
///   `Method` enum has the variant **commented out**, so there is no wire
///   format to send it in.
pub const UNSUPPORTED_AUTH_METHODS: &[UnsupportedAuthMethod] = &[
    UnsupportedAuthMethod {
        method: "gssapi-with-mic",
        reason: "a system Kerberos/SSPI library, which this build does not link",
    },
    UnsupportedAuthMethod {
        method: "hostbased",
        reason: "the host-based method, which the SSH stack cannot send",
    },
];

/// One authentication method this build does not implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedAuthMethod {
    /// The method's name, as `ssh_config(5)` spells it.
    pub method: &'static str,
    /// Why this build does not have it.
    pub reason: &'static str,
}

impl UnsupportedAuthMethod {
    /// The sentence a person reads.
    ///
    /// It names the **method** and says what happened to it — the two things
    /// a person needs to decide what to do: remove the name from the config,
    /// or wait for the build that has the method.
    pub fn sentence(&self) -> String {
        unsupported_auth_sentence(self.method)
    }
}

/// The sentence for a method this build does not implement.
///
/// ## Why it is a **function** and not a string in two places
///
/// Because the sentence is read in two places — `emt validate` (through
/// the diagnostics) and `emt show` (beside the host's auth row) — and two
/// spellings of one sentence are two answers to "what does the tool say about
/// this method".
pub fn unsupported_auth_sentence(method: &str) -> String {
    format!("{method} is not supported by this build and was ignored")
}

/// The table's entry for a method's name — `None` when this build has the
/// method (or when the name is not a method at all).
///
/// The comparison is **case-insensitive**, for the reason
/// [`spec_for`] gives: `ssh_config(5)` says "Keywords are case insensitive".
pub fn auth_method_spec_for(name: &str) -> Option<&'static UnsupportedAuthMethod> {
    UNSUPPORTED_AUTH_METHODS
        .iter()
        .find(|spec| spec.method.eq_ignore_ascii_case(name.trim()))
}

/// Where a directive was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A line of a file — the config itself or one it `Include`s.
    File {
        /// The file the line is in.
        file: PathBuf,
        /// The line, 1-based.
        line: u32,
    },
    /// The **command line** (`-o Key=Value`): no file and no line.
    CommandLine,
}

impl Location {
    /// The place, as the reader sees it: `file:line`, or the command line's
    /// own name (`<command line>` — the program's own name for it, the one
    /// `emt show` prints as the origin of a command-line value).
    pub fn text(&self) -> String {
        match self {
            Location::File { file, line } => format!("{}:{}", file.display(), line),
            Location::CommandLine => COMMAND_LINE_SOURCE.to_string(),
        }
    }
}

/// A directive this build does not honour, and where it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedDirective {
    /// The directive's name, in the spelling of the table.
    pub key: String,
    /// The value as it was written.
    pub value: String,
    /// Where it was written.
    pub location: Location,
    /// The phase (or the version) that builds it.
    pub phase: &'static str,
    /// What the directive would do.
    pub reason: &'static str,
}

impl UnsupportedDirective {
    /// The sentence a person reads.
    ///
    /// It names the **directive**, the **place** and the **phase that builds
    /// it** — the three things a person needs to decide what to do: remove
    /// the line, or wait for the build that has it.
    pub fn sentence(&self) -> String {
        format!(
            "the `{}` directive at {} is not supported ({})",
            self.key,
            self.location.text(),
            self.reason
        )
    }
}

/// Which section of the config the scanner is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// The header of the file: the directives there are global and apply to
    /// every host.
    None,
    /// A `Host` block.
    Host,
    /// A `Match` section.
    Match,
}

/// The state machine that decides whether a directive belongs to **this**
/// host and whether this build honours it.
///
/// ## Why a state machine and not a filter over a list
///
/// Because the question "does this directive belong to this host?" is a
/// question about **where the line is**: a `LocalForward` in another host's
/// block is not this host's directive, and a `LocalForward` in the header of
/// the file is **every** host's directive. A filter over a flat list of
/// directives cannot answer either, and the answer has to be the **same** one
/// the resolution gives — otherwise the refusal would name a line that does
/// not apply.
#[derive(Debug, Clone)]
pub struct UnsupportedScanner {
    /// The alias the scan is about.
    alias: String,
    /// The section in force.
    section: Section,
    /// Whether the section's block applies to the alias.
    active: bool,
}

impl UnsupportedScanner {
    /// A scanner for `alias`.
    pub fn new(alias: &str) -> Self {
        Self {
            alias: alias.to_string(),
            section: Section::None,
            active: true,
        }
    }

    /// A `Host` block opens: it applies to the alias when its patterns match
    /// it (`ssh_config(5)`'s pattern rules — the **same** function the
    /// resolution uses).
    pub fn host_begin(&mut self, patterns: &[String]) -> bool {
        self.section = Section::Host;
        self.active = host_matches(patterns, &self.alias);
        self.active
    }

    /// A `Match` section opens: it applies when the caller says so — the
    /// caller is the one that knows the criteria (`match_applies`), so the
    /// rule is not written twice.
    pub fn match_begin(&mut self, applies: bool) {
        self.section = Section::Match;
        self.active = applies;
    }

    /// A `Match` section closes: the directives after it are global again.
    pub fn match_end(&mut self) {
        self.section = Section::None;
        self.active = true;
    }

    /// Whether a directive **at this point** of the scan belongs to this host.
    ///
    /// It is the question the table is asked *after* — and it is asked by the
    /// **forward** directives too (`crate::forwards`): a `LocalForward` in
    /// another host's block is not this host's forward, and one rule has to
    /// answer for both, or the two would drift apart.
    pub fn applies(&self) -> bool {
        self.section == Section::None || self.active
    }

    /// A directive of a file — the answer is `Some` when it belongs to this
    /// host **and** this build does not honour it.
    pub fn directive(&self, d: &Directive) -> Option<UnsupportedDirective> {
        if !self.applies() {
            return None;
        }
        let spec = spec_for(&d.key)?;
        Some(UnsupportedDirective {
            key: spec.key.to_string(),
            value: d.value.clone(),
            location: Location::File {
                file: d.file.clone(),
                line: d.line,
            },
            phase: spec.phase,
            reason: spec.reason,
        })
    }
}

/// The directives of `config` that this build does not honour **for `alias`**.
///
/// ## What it sees, and what it does not
///
/// It walks the config **as it was parsed** and reads **no file**: the
/// function is pure — no I/O, no clock. A config whose `Include`s were
/// expanded into its stream carries the included files' blocks, and their
/// directives are found; a config that was parsed with the `Include`s left
/// unresolved does not carry them, and the **resolution's** walk (which does
/// descend into them) is the one that finds those.
///
/// The two agree on everything else, and
/// `crates/emuterra-sshconf/tests/unsupported.rs` holds the test that says so.
pub fn unsupported_for(config: &ParsedConfig, alias: &str) -> Vec<UnsupportedDirective> {
    let mut scanner = UnsupportedScanner::new(alias);
    let mut found: Vec<UnsupportedDirective> = Vec::new();
    // The host name in force — the `Match host` criterion is about it, and it
    // is the alias until a `HostName` says otherwise.
    let mut host = alias.to_string();
    for item in &config.stream {
        match item {
            crate::parser::Item::GroupComment { .. } => {}
            crate::parser::Item::HostBegin { patterns, .. } => {
                host = alias.to_string();
                scanner.host_begin(patterns);
            }
            crate::parser::Item::MatchBegin { conditions, .. } => {
                scanner.match_begin(match_applies(conditions, alias, &host));
            }
            crate::parser::Item::MatchEnd { .. } => scanner.match_end(),
            crate::parser::Item::Dir(d) => {
                if d.key.eq_ignore_ascii_case("hostname") {
                    host = d.value.clone();
                }
                if let Some(found_one) = scanner.directive(d) {
                    found.push(found_one);
                }
            }
        }
    }
    found
}

/// The directives of a **command line** that this build does not honour.
///
/// The command line and the file are **one rule**: a `-o ProxyCommand=…` is
/// refused exactly as the file's `ProxyCommand` is, and the place it is
/// reported from is the command line's own name — a command line has no
/// lines.
///
/// The three **forward** directives are not in the table, so a `-o
/// LocalForward=…` is **not** refused here: it is read as a forward
/// ([`crate::forwards`]).
pub fn unsupported_in_command_line(pairs: &[(String, String)]) -> Vec<UnsupportedDirective> {
    pairs
        .iter()
        .filter_map(|(key, value)| {
            let spec = spec_for(key)?;
            Some(UnsupportedDirective {
                key: spec.key.to_string(),
                value: value.clone(),
                location: Location::CommandLine,
                phase: spec.phase,
                reason: spec.reason,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_keeps_only_the_remaining_unsupported_directives() {
        let keys: Vec<&str> = UNSUPPORTED_DIRECTIVES.iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            vec!["LocalCommand", "PermitLocalCommand", "ProxyCommand",],
            "the table is this list, in this order — the three forward \
             directives are honoured and are not in it any more"
        );
    }

    #[test]
    fn the_table_is_read_case_insensitively() {
        assert!(spec_for("proxycommand").is_some());
        assert!(spec_for("  ProxyCommand  ").is_some());
        assert!(spec_for("Port").is_none());
    }

    #[test]
    fn host_begin_returns_the_block_match_result() {
        let mut scanner = UnsupportedScanner::new("web-1");
        assert!(scanner.host_begin(&["web-*".to_string()]));
        assert!(scanner.applies());
        assert!(!scanner.host_begin(&["db-*".to_string()]));
        assert!(!scanner.applies());
    }
}
