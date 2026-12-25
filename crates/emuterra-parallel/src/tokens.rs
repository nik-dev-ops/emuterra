//! The **token substitution** of a parallel run's command.
//!
//! ## The tokens
//!
//! | Token | The value |
//! |---|---|
//! | `%h` | the host name |
//! | `%u` | the user |
//! | `%p` | the port |
//! | `%n` | the alias |
//! | `%d` | the group path — the folder the host sits in |
//! | `%%` | a literal `%` |
//!
//! The five tokens are the five **resolved** values a host has
//! ([`HostFacts`]), one for one, and the values are inserted **verbatim** — no
//! shell quoting is added, because the command is the person's own and a quoted
//! hostname changes its meaning.
//!
//! ## The two rules that are decisions
//!
//! * **A token whose value this host does not have stays in the command, and
//!   the token is reported.** The value is *unknown*, not *empty*: a host with
//!   no user has a command that still says `%u`, so the row can say which
//!   token it could not fill, and a person sees the command that was run
//!   rather than a command with a hole in it.
//! * **A token this build does not know stays in the command too.** A `%` in
//!   front of a character that is not one of the five is not ours to
//!   interpret — `date +%Z` is a command that works — so the text is left
//!   exactly as it was and the token is reported, which is the difference
//!   between "we did not fill this in" and "we did not touch this".
//!
//! ## Sans-IO
//!
//! Nothing here reads a clock, a file or the environment. The substitution is a
//! function of the command and the facts, and the same command and the same
//! facts always give the same bytes.

use emuterra_session::filter::HostFacts;

/// A token the substitution could not fill in.
///
/// The five known tokens are named; a token this build does not know carries
/// the character that was in front of the `%`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingToken {
    /// `%h` — the host name.
    Host,
    /// `%u` — the user.
    User,
    /// `%p` — the port.
    Port,
    /// `%n` — the alias.
    Name,
    /// `%d` — the group path.
    Directory,
    /// A token this build does not know — the character after the `%`.
    Unknown(char),
}

impl MissingToken {
    /// The token as it is written in the command.
    ///
    /// The **unknown** token answers the text it was written with, so a row
    /// that prints the token prints what the person typed.
    pub fn as_str(self) -> String {
        match self {
            MissingToken::Host => "%h".to_string(),
            MissingToken::User => "%u".to_string(),
            MissingToken::Port => "%p".to_string(),
            MissingToken::Name => "%n".to_string(),
            MissingToken::Directory => "%d".to_string(),
            MissingToken::Unknown(c) => format!("%{c}"),
        }
    }
}

impl std::fmt::Display for MissingToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.as_str())
    }
}

/// Substitute the tokens of `command` with the resolved values of `facts`.
///
/// Returns the command and the **tokens that were not filled in**.
///
/// The two are returned together and not one after the other, because the
/// caller needs both for the same row: the command that was run and the
/// reason it was not the command the person wrote.
pub fn substitute(command: &str, facts: &HostFacts) -> (String, Vec<MissingToken>) {
    let mut out = String::with_capacity(command.len());
    let mut missing: Vec<MissingToken> = Vec::new();
    let bytes: Vec<char> = command.chars().collect();
    let mut i = 0usize;

    while i < bytes.len() {
        let c = bytes[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        // A `%` at the very end of the command is text, not a token.
        let Some(next) = bytes.get(i + 1).copied() else {
            out.push('%');
            i += 1;
            continue;
        };
        if next == '%' {
            out.push('%');
            i += 2;
            continue;
        }
        match token_of(next) {
            Some(token) => {
                let value = value_of(token, facts);
                match value {
                    // An unknown value: the token **stays**, and the row says
                    // which token it was.
                    None => {
                        out.push('%');
                        out.push(next);
                        missing.push(token);
                    }
                    Some(value) => out.push_str(&value),
                }
                i += 2;
            }
            None => {
                // Not ours to interpret: the text stays exactly as it was.
                out.push('%');
                out.push(next);
                missing.push(MissingToken::Unknown(next));
                i += 2;
            }
        }
    }

    (out, missing)
}

/// The token a character stands for.
fn token_of(c: char) -> Option<MissingToken> {
    match c {
        'h' => Some(MissingToken::Host),
        'u' => Some(MissingToken::User),
        'p' => Some(MissingToken::Port),
        'n' => Some(MissingToken::Name),
        'd' => Some(MissingToken::Directory),
        _ => None,
    }
}

/// The value of a token for these facts, or `None` when this host does not
/// have one.
///
/// **Empty is unknown.** A resolved value that is empty is a value the
/// resolution did not produce — and an empty string substituted into a
/// command would leave a command that looks as if it were complete.
fn value_of(token: MissingToken, facts: &HostFacts) -> Option<String> {
    let raw = match token {
        MissingToken::Host => &facts.hostname,
        MissingToken::User => &facts.user,
        MissingToken::Port => &facts.port,
        MissingToken::Name => &facts.alias,
        MissingToken::Directory => &facts.group,
        MissingToken::Unknown(_) => return None,
    };
    if raw.is_empty() {
        None
    } else {
        Some(raw.clone())
    }
}
