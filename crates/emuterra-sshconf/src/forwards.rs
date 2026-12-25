//! The three forwarding directives of `ssh_config(5)` — **read**, not
//! refused.
//!
//! ## What this is
//!
//! `LocalForward`, `RemoteForward` and `DynamicForward` are the config's own
//! spelling of the three forwards the tunnels runtime runs. They used to be
//! in [`crate::unsupported`]'s refused table.
//!
//! So this module is the **reader's** half of the change: the directives are
//! collected **while the resolution walks the file** (the walk is the pass
//! that knows which blocks belong to this alias and which files the config
//! `Include`s), and each one keeps **the place it was written** — the
//! `file:line` a person can go and look at.
//!
//! ## What this module does **not** do
//!
//! It does not parse the value and it does not run anything: the value is
//! OpenSSH's spelling and it is read by the **core** (`emuterra-core`'s
//! `forwards` module), which is where the tunnels runtime lives. This crate
//! is the config's vocabulary; the core is the program's.
//!
//! ## The command line is the same rule
//!
//! A `-o LocalForward=…` is the same directive as the file's line, and it is
//! collected the same way — with the command line's own name as its place
//! (a command line has no lines).

use crate::parser::Directive;
use crate::unsupported::Location;

/// Which kind of forward a directive names.
///
/// The three names are the protocol's own (`ssh_config(5)`), and they are
/// **not** the model's `TunnelKind` — the config crate does not depend on
/// the tunnels crate, and the core maps one onto the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardKind {
    /// `LocalForward` — a local listener that the server connects out of.
    Local,
    /// `RemoteForward` — a listener the **server** opens.
    Remote,
    /// `DynamicForward` — a local SOCKS5 proxy.
    Dynamic,
}

impl ForwardKind {
    /// The directive's name, as `ssh_config(5)` spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            ForwardKind::Local => "LocalForward",
            ForwardKind::Remote => "RemoteForward",
            ForwardKind::Dynamic => "DynamicForward",
        }
    }

    /// The kind a **directive's name** names.
    ///
    /// The comparison is **case-insensitive**, because `ssh_config(5)` says
    /// "Keywords are case insensitive" — and a reader that answered for
    /// `localforward` but not for `LocalForward` would have a hole in the
    /// middle of the alphabet.
    pub fn of_key(key: &str) -> Option<Self> {
        let key = key.trim();
        if key.eq_ignore_ascii_case("LocalForward") {
            Some(ForwardKind::Local)
        } else if key.eq_ignore_ascii_case("RemoteForward") {
            Some(ForwardKind::Remote)
        } else if key.eq_ignore_ascii_case("DynamicForward") {
            Some(ForwardKind::Dynamic)
        } else {
            None
        }
    }

    /// The kind a **directive** names — `None` for every other directive.
    pub fn of_directive(directive: &Directive) -> Option<Self> {
        ForwardKind::of_key(&directive.key)
    }
}

/// One forwarding directive of a host's own configuration, and where it was
/// written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardDirective {
    /// Which kind of forward it is.
    pub kind: ForwardKind,
    /// The value **as it was written** — OpenSSH's spelling, read by the core.
    pub value: String,
    /// Where it was written.
    pub location: Location,
}

impl ForwardDirective {
    /// The directive, of a file's line.
    pub fn in_file(kind: ForwardKind, value: &str, file: std::path::PathBuf, line: u32) -> Self {
        Self {
            kind,
            value: value.to_string(),
            location: Location::File { file, line },
        }
    }

    /// The directive, of the **command line** (`-o Key=Value`).
    pub fn in_command_line(kind: ForwardKind, value: &str) -> Self {
        Self {
            kind,
            value: value.to_string(),
            location: Location::CommandLine,
        }
    }

    /// The sentence a person reads when the forward cannot be run.
    ///
    /// It names the **directive**, the **place** and the **value** — the
    /// three things a person needs to go and fix the line.
    pub fn sentence(&self) -> String {
        format!(
            "the `{}` directive at {} cannot be run: `{}`",
            self.kind.as_str(),
            self.location.text(),
            self.value
        )
    }
}
