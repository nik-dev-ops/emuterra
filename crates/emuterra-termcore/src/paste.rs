//! Bracketed paste, and the paste-safety analyser.
//!
//! ## Two things live here, and they are different in kind
//!
//! * [`bracket`] is **protocol**: it is what the bytes on the wire are when a
//!   program asked for bracketed paste. It is a function of the text and of the
//!   program's mode, and nothing else.
//! * [`analyse_paste`] is **policy**: it is a set of **named findings** about a
//!   text a person is about to paste, and the window decides what to do with
//!   them. It is **not** a security boundary and the guide says so: it sees
//!   text, it cannot see what the text will do, and a rule it does not know
//!   about passes through it.
//!
//! ## Why this crate
//!
//! It is **pure and GUI-free**, and it is in `emuterra-termcore` rather than in
//! `emuterra-ui` for the same reason the mouse encoder is: the CLI reads the
//! settings without the terminal engine, and a paste analysis that only the
//! window could run would be a paste analysis the shell could not ask for.
//!
//! ## The end marker is the whole point of the boundary
//!
//! A bracketed paste is `ESC [ 200 ~ … ESC [ 201 ~`, and the **payload** is
//! whatever is between the two. A payload that contains `ESC [ 201 ~` ends the
//! bracket **early**, and everything after it is typed input: the program sees
//! the end of the paste, and then a command that the person never pasted as a
//! command. That is the shape of an injection, and the payload is the only
//! part the person did not write.
//!
//! So [`strip_markers`] removes the markers **from the payload**, and
//! [`bracket`] wraps what is left. The alternative — refusing the paste — is
//! worse: a text that merely *mentions* the marker would then be impossible to
//! paste at all, and the person would have to edit it by hand.

use crate::modes::Modes;
use std::ops::Range;

/// The marker that **opens** a bracketed paste (`CSI 200 ~`).
pub const PASTE_START: &str = "\x1b[200~";

/// The marker that **closes** a bracketed paste (`CSI 201 ~`).
pub const PASTE_END: &str = "\x1b[201~";

/// The bytes a paste is sent as.
///
/// ## Why the payload is normalised first
///
/// A clipboard holds what the person's other program put there, and that is
/// usually Windows or Unix line endings. A terminal's `Enter` is a **carriage
/// return** (`\r`), so a `\r\n` that went out as it was would move the cursor
/// twice and leave a line feed in the middle of the command line. Every line
/// break therefore becomes a single `\r` — that is what a terminal sends, and
/// it is the same normalisation the pty does on the way in
/// ([`crate::onlcr`]).
///
/// ## Why the markers are stripped from the payload
///
/// See the module's header: a payload that carries the end marker closes the
/// bracket early. The markers are removed **whatever** the mode is, because a
/// payload is a payload and the markers belong to the protocol, not to the
/// text.
///
/// ## Why the mode is the only thing that decides the wrapper
///
/// The program asked for it (`CSI ? 2004 h`) and the terminal honours it. A
/// window that wrapped anyway would make `vim` treat a paste as typed
/// characters — which is the whole reason bracketed paste exists.
pub fn bracket(text: &str, modes: &Modes) -> Vec<u8> {
    bracket_with(text, modes.bracketed_paste)
}

/// The bytes a paste is sent as, with the wrapper decided by a `bool`.
///
/// The same function as [`bracket`] for the case where the **setting**
/// (`terminal.bracketed_paste`) has the last word: a person who turned the
/// bracket off gets raw bytes even from a program that asked for the bracket.
/// The two answers cannot disagree, because they are one function.
pub fn bracket_with(text: &str, bracketed: bool) -> Vec<u8> {
    let payload = normalise_newlines(&strip_markers(text));
    let mut out = Vec::with_capacity(payload.len() + PASTE_START.len() + PASTE_END.len());
    if bracketed {
        out.extend_from_slice(PASTE_START.as_bytes());
    }
    out.extend_from_slice(payload.as_bytes());
    if bracketed {
        out.extend_from_slice(PASTE_END.as_bytes());
    }
    out
}

/// Removes the paste's own markers from a payload.
///
/// **Both** of them: the end marker would close the bracket early, and the
/// start marker would open a second bracket inside the first — a program that
/// counts the brackets would be off by one.
///
/// The removal is a plain string replacement and not a scan for the byte
/// sequence, because the marker is a **byte** sequence (`ESC [ 2 0 1 ~`) and
/// the payload is text: a `U+001B` in the text *is* the escape, and there is
/// no other spelling of it.
pub fn strip_markers(text: &str) -> String {
    text.replace(PASTE_END, "").replace(PASTE_START, "")
}

/// Every line break becomes a carriage return.
///
/// `\r\n` becomes **one** `\r` (not two), a lone `\n` becomes `\r`, and a lone
/// `\r` stays. The result is what a terminal's own `Enter` sends.
pub fn normalise_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                // `\r\n` is one break, not two.
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\r');
            }
            '\n' => out.push('\r'),
            other => out.push(other),
        }
    }
    out
}

/// One check the analyser can make about a paste.
///
/// The set is a **list key** (`terminal.paste_checks`), so a person can drop a
/// check that cries wolf — and each name here is the name in that list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    /// A word that mixes two scripts: `cаt` with a Cyrillic `а`.
    Homograph,
    /// A download piped into a shell: `curl … | sh`, `| sudo bash`.
    PipeToShell,
    /// A character that is not drawn: a zero-width space, a bidi override, a
    /// non-breaking space where a space is expected.
    Invisible,
    /// A redirect into a profile that a login shell reads: `>> ~/.bashrc`.
    RedirectProfile,
    /// An archive unpacked into the root: `tar xf a.tar -C /`.
    UnpackToRoot,
    /// A multi-line paste while the program has **not** asked for bracketed
    /// paste: the shell runs every line.
    Newline,
}

impl Check {
    /// Every check, in the order the schema lists them.
    pub const ALL: [Check; 6] = [
        Check::Homograph,
        Check::PipeToShell,
        Check::Invisible,
        Check::RedirectProfile,
        Check::UnpackToRoot,
        Check::Newline,
    ];

    /// The name in `terminal.paste_checks` and in the CLI's output.
    pub fn name(self) -> &'static str {
        match self {
            Check::Homograph => "homograph",
            Check::PipeToShell => "pipe_to_shell",
            Check::Invisible => "invisible",
            Check::RedirectProfile => "redirect_profile",
            Check::UnpackToRoot => "unpack_root",
            Check::Newline => "newline",
        }
    }

    /// The check a name stands for, or `None` for a name this build does not
    /// know.
    ///
    /// `None` and not "the default": a settings file with a name this build
    /// does not have must not silently mean "all the checks" — that would be a
    /// person who turned a check **off** getting it back.
    pub fn parse(name: &str) -> Option<Check> {
        Check::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The sentence the dialog shows for this check.
    ///
    /// A **reason and not a score**: "a number nobody can act on" was the
    /// alternative that was rejected, and the reason is what a person reads
    /// before they decide.
    pub fn reason(self) -> &'static str {
        match self {
            Check::Homograph => {
                "the word mixes letters from two scripts — it may not be the word it looks like"
            }
            Check::PipeToShell => "the text is piped into a shell — it runs what it downloaded",
            Check::Invisible => {
                "the text holds a character that is not drawn — it may hide something"
            }
            Check::RedirectProfile => {
                "the text is redirected into a profile file — every new shell reads it"
            }
            Check::UnpackToRoot => "the text unpacks an archive over the root directory",
            Check::Newline => {
                "the text has more than one line and the program did not ask for bracketed paste \
                 — the shell runs every line"
            }
        }
    }
}

/// One thing the analyser found in a paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteFinding {
    /// Which check found it.
    pub check: Check,
    /// The **byte** range of the text the finding is about.
    ///
    /// Bytes and not characters: the range is used to cut the text, and a
    /// character index would need a second walk to become a byte index. The
    /// range is always on a character boundary.
    pub span: Range<usize>,
    /// The matched text, **drawn** so that what is invisible is visible.
    ///
    /// A finding about a zero-width space that shows a zero-width space is a
    /// finding nobody can act on, so every character that is not drawn becomes
    /// `<U+XXXX>` in the excerpt.
    pub excerpt: String,
    /// The sentence the dialog shows.
    pub reason: String,
}

/// The checks a paste is analysed with, and the findings.
///
/// ## The order is **the text's**, not the check's
///
/// A person reads the dialog from the top, and the top has to be the first
/// thing in the paste that is wrong. Two findings at the same place are
/// ordered by [`Check`]'s own order, so the list is stable.
pub fn analyse_paste(text: &str, checks: &[Check]) -> Vec<PasteFinding> {
    analyse_paste_in(text, checks, false)
}

/// The checks a paste is analysed with, the findings, and whether the program
/// asked for bracketed paste.
///
/// ## Why the bracketed flag is an argument and not a global
///
/// A bracketed paste suppresses **one** finding — [`Check::Newline`] — and only
/// that one: the program is isolating the paste, but a `U+202E` inside it is
/// still in the text. The flag is an argument because the caller is the only
/// one who knows the program's mode, and because the CLI has no session at all
/// (there, the paste is analysed as if nothing had asked for a bracket, which
/// is the honest answer for a text on a disk).
pub fn analyse_paste_in(text: &str, checks: &[Check], bracketed: bool) -> Vec<PasteFinding> {
    let mut findings = Vec::new();
    for check in checks {
        match check {
            Check::Homograph => findings.extend(homographs(text)),
            Check::PipeToShell => findings.extend(pipes_to_shell(text)),
            Check::Invisible => findings.extend(invisibles(text)),
            Check::RedirectProfile => findings.extend(redirects_into_profiles(text)),
            Check::UnpackToRoot => findings.extend(unpacks_to_root(text)),
            Check::Newline => {
                if !bracketed {
                    findings.extend(newlines(text));
                }
            }
        }
    }
    findings.sort_by(|a, b| a.span.start.cmp(&b.span.start).then(a.check.cmp(&b.check)));
    findings
}

/// What the window does with a paste the person was asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteDecision {
    /// Send it as it is.
    Send,
    /// Send it with the line breaks flattened — the shell runs one line.
    SendWithoutNewlines,
    /// Send nothing.
    Cancel,
}

impl PasteDecision {
    /// The text a [`PasteDecision::SendWithoutNewlines`] sends.
    ///
    /// Every line break becomes a **space**, and not nothing: `rm -rf /tmp/x`
    /// and `ls` on two lines must not become `rm -rf /tmp/xls`, which is a
    /// different command with a different meaning. A space is visible, and a
    /// person who reads the flattened text can see that the paste is not what
    /// it was.
    ///
    /// The result is **not** the same command as the original — that is the
    /// point of the button, and the dialog says so.
    pub fn flatten_newlines(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push(' ');
                }
                '\n' => out.push(' '),
                other => out.push(other),
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The checks
// ---------------------------------------------------------------------------

/// The scripts the homograph check knows about.
///
/// ## Why a table and not a crate
///
/// A crate that answers "which script is this character in" is a **Unicode
/// version** away from being wrong, and this repository does not add a package
/// for a table of six ranges. The table below is the set of scripts whose
/// letters **look like Latin letters** and are therefore the ones a homograph
/// can hide in — which is the attack, and not the general question.
///
/// The scripts that are **not** in the table (Han, Arabic-Indic, Devanagari,
/// …) are `Unknown`, and a word that mixes Latin with an unknown script is
/// **not** a finding: `ls命令` is ordinary text in a Chinese terminal and a
/// check that cried wolf there would be switched off within a week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Armenian,
    Hebrew,
    Arabic,
    /// A script the table does not know, or a character that belongs to no
    /// script (a digit, a punctuation mark, a combining mark).
    Unknown,
}

/// The script a character belongs to, or [`Script::Unknown`].
fn script_of(c: char) -> Script {
    match c as u32 {
        // Latin: ASCII, Latin-1 Supplement's letters, Latin Extended-A and -B,
        // Latin Extended Additional.
        0x0041..=0x005A | 0x0061..=0x007A | 0x00C0..=0x024F | 0x1E00..=0x1EFF => Script::Latin,
        // Cyrillic: the main block, the supplement, the extended-A and the
        // historic forms.
        0x0400..=0x052F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Script::Cyrillic,
        // Greek and Greek Extended.
        0x0370..=0x03FF | 0x1F00..=0x1FFF => Script::Greek,
        // Armenian.
        0x0530..=0x058F => Script::Armenian,
        // Hebrew.
        0x0590..=0x05FF => Script::Hebrew,
        // Arabic, Arabic Supplement, Arabic Extended-A, Presentation Forms-A
        // and -B.
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            Script::Arabic
        }
        _ => Script::Unknown,
    }
}

/// A **word**: a maximal run of letters.
///
/// The run stops at anything that is not a letter, so `cat` is one word and
/// `cat.` is one word too. Digits are not letters and are not part of a word:
/// `sha256sum` is one word, and `utf8` is one word — but the check is about
/// *letters*, and a digit cannot be a confusable letter.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if c.is_alphabetic() {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            out.push(s..i);
        }
    }
    if let Some(s) = start {
        out.push(s..text.len());
    }
    out
}

/// The words that mix two scripts.
fn homographs(text: &str) -> Vec<PasteFinding> {
    let mut out = Vec::new();
    for span in words(text) {
        let word = &text[span.clone()];
        let mut scripts: Vec<Script> = Vec::new();
        for c in word.chars() {
            let s = script_of(c);
            if s == Script::Unknown {
                continue;
            }
            if !scripts.contains(&s) {
                scripts.push(s);
            }
        }
        // **Two** known scripts in one word. One is not a finding: a word in
        // Cyrillic is a word in Cyrillic.
        if scripts.len() >= 2 {
            out.push(finding(
                Check::Homograph,
                text,
                span.clone(),
                format!(
                    "the word '{}' mixes {} letters",
                    excerpt_of(text, span.clone()),
                    scripts
                        .iter()
                        .map(script_name)
                        .collect::<Vec<_>>()
                        .join(" and ")
                ),
            ));
        }
    }
    out
}

/// The name of a script, for the finding's sentence.
fn script_name(s: &Script) -> &'static str {
    match s {
        Script::Latin => "Latin",
        Script::Cyrillic => "Cyrillic",
        Script::Greek => "Greek",
        Script::Armenian => "Armenian",
        Script::Hebrew => "Hebrew",
        Script::Arabic => "Arabic",
        Script::Unknown => "unknown",
    }
}

/// The programs that **run** what is piped into them.
const SHELLS: [&str; 12] = [
    "sh", "bash", "zsh", "dash", "ksh", "csh", "fish", "python", "python3", "perl", "ruby", "node",
];

/// The lines that pipe something into a program that runs it.
fn pipes_to_shell(text: &str) -> Vec<PasteFinding> {
    let mut out = Vec::new();
    for (line_span, line) in lines(text) {
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] != b'|' {
                i += 1;
                continue;
            }
            // `||` is a shell operator, not a pipe.
            if bytes.get(i + 1) == Some(&b'|') {
                i += 2;
                continue;
            }
            let rest = &line[i + 1..];
            let word = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .to_string();
            let is_shell = SHELLS.contains(&word.as_str());
            let is_sudo = word == "sudo";
            if is_shell || is_sudo {
                // The **whole line** is the span: a person deciding whether to
                // paste wants to see the command, not the pipe alone.
                out.push(finding(
                    Check::PipeToShell,
                    text,
                    line_span.clone(),
                    if is_sudo {
                        "the text is piped into sudo".to_string()
                    } else {
                        format!("the text is piped into {word}")
                    },
                ));
                break;
            }
            i += 1;
        }
    }
    out
}

/// The characters that are not drawn.
fn invisibles(text: &str) -> Vec<PasteFinding> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for i in 0..chars.len() {
        let (at, c) = chars[i];
        let invisible = match c {
            // The zero-width space, the zero-width non-joiner, the word joiner
            // and the byte-order mark: nothing is drawn, and everything is
            // read.
            '\u{200B}' | '\u{200C}' | '\u{2060}' | '\u{FEFF}' => true,
            // The zero-width **joiner** is the exception: it is part of an
            // emoji sequence, and a check that flagged every family emoji
            // would be switched off within a day. It is allowed **only** when
            // it joins two emoji — that is, when the character before it is
            // one — and it is a finding everywhere else.
            '\u{200D}' => !is_emoji_base(
                i.checked_sub(1)
                    .and_then(|j| chars.get(j).map(|(_, c)| *c))
                    .as_ref(),
            ),
            // The bidi controls: they reorder what is on the screen without
            // changing the bytes.
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => true,
            // The non-breaking space: a space that is not a space, so a command
            // that looks like two words is one word.
            '\u{00A0}' => true,
            _ => false,
        };
        if !invisible {
            continue;
        }
        let end = at + c.len_utf8();
        let reason = match c {
            '\u{200D}' => "a zero-width joiner outside an emoji sequence",
            '\u{00A0}' => "a non-breaking space where a space is expected",
            _ => "a character that is not drawn",
        };
        out.push(finding(
            Check::Invisible,
            text,
            at..end,
            format!("{reason} (U+{:04X})", c as u32),
        ));
    }
    out
}

/// Whether a character can be the base of an emoji sequence.
///
/// The ranges are the pictographic blocks: the emoji, the pictographs, the
/// dingbats and the arrows-and-miscellaneous block that holds the older
/// emoji. A variation selector (`U+FE0F`) counts too, because `❤️` is a
/// heart plus a variation selector and a ZWJ after one of those is still an
/// emoji joiner.
fn is_emoji_base(c: Option<&char>) -> bool {
    let Some(c) = c else { return false };
    let v = *c as u32;
    (0x1F000..=0x1FAFF).contains(&v)
        || (0x2600..=0x27BF).contains(&v)
        || (0x2B00..=0x2BFF).contains(&v)
        || v == 0xFE0F
        || v == 0x200D
}

/// The profile files a login shell reads.
const PROFILES: [&str; 4] = [".bashrc", ".profile", ".zshrc", "authorized_keys"];

/// The redirects that write into a profile file.
fn redirects_into_profiles(text: &str) -> Vec<PasteFinding> {
    let mut out = Vec::new();
    for (line_span, line) in lines(text) {
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] != b'>' {
                i += 1;
                continue;
            }
            // `->` is an arrow, not a redirect.
            if i > 0 && bytes[i - 1] == b'-' {
                i += 1;
                continue;
            }
            // The target: what is after the `>`, up to the end of the word.
            let rest = &line[i + 1..];
            let target = rest.trim_start();
            let target_word = target
                .split(|c: char| c.is_whitespace() || c == ';' || c == '&' || c == '|')
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| c == '"' || c == '\'');
            let name = target_word.rsplit('/').next().unwrap_or("");
            if PROFILES.contains(&name) {
                // The **whole line** is the span, for the reason the pipe's is.
                out.push(finding(
                    Check::RedirectProfile,
                    text,
                    line_span.clone(),
                    format!("the text is redirected into {target_word}"),
                ));
                break;
            }
            i += 1;
        }
    }
    out
}

/// The archives that are unpacked over the root directory.
fn unpacks_to_root(text: &str) -> Vec<PasteFinding> {
    let mut out = Vec::new();
    for (line_span, line) in lines(text) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let is_tar = words.contains(&"tar");
        let is_unzip = words.contains(&"unzip");
        if !is_tar && !is_unzip {
            continue;
        }
        // `-C /` and `-d /` — the root, and nothing else after the slash.
        //
        // The directory is the **next word**: `-C` and `/` are two words, and
        // a check that read the flag and expected the path inside it would
        // never see a root.
        let flag = if is_tar { "-C" } else { "-d" };
        let mut to_root = false;
        let mut j = 0usize;
        while j < words.len() {
            let w = words[j];
            let target = if w == flag {
                words.get(j + 1).copied().unwrap_or("")
            } else if let Some(rest) = w.strip_prefix(flag) {
                if rest.is_empty() {
                    continue;
                }
                rest
            } else {
                j += 1;
                continue;
            };
            if target == "/" {
                to_root = true;
                break;
            }
            j += 1;
        }
        if to_root {
            out.push(finding(
                Check::UnpackToRoot,
                text,
                line_span.clone(),
                "the archive is unpacked over the root directory".to_string(),
            ));
            continue;
        }
        // `tar` with an **absolute path** and no `-C` at all: the archive's own
        // paths decide where the files land.
        if is_tar && !words.iter().any(|w| w.starts_with("-C")) {
            let absolute = words
                .iter()
                .any(|w| w.starts_with('/') && !w.starts_with("//"));
            if absolute {
                out.push(finding(
                    Check::UnpackToRoot,
                    text,
                    line_span.clone(),
                    "the archive is unpacked with an absolute path and no -C".to_string(),
                ));
            }
        }
    }
    out
}

/// The multi-line pastes.
///
/// ## What counts as "more than one line"
///
/// A text that **ends** with a line break is one line and an empty one — and
/// `ls -la\n` is what every "copy the command" puts on the clipboard. A text
/// with a break **before** its end is two commands, and that is the finding.
fn newlines(text: &str) -> Vec<PasteFinding> {
    let trimmed = text.strip_suffix('\n').unwrap_or(text);
    let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
    if !trimmed.contains('\n') && !trimmed.contains('\r') {
        return Vec::new();
    }
    vec![finding(
        Check::Newline,
        text,
        0..text.len(),
        format!("the text has {} lines", trimmed.lines().count().max(2)),
    )]
}

/// The text's lines, with their byte ranges.
fn lines(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            out.push((start..i, &text[start..i]));
            start = i + 1;
        }
    }
    out.push((start..text.len(), &text[start..]));
    out
}

/// A finding, with its excerpt drawn.
fn finding(check: Check, text: &str, span: Range<usize>, detail: String) -> PasteFinding {
    PasteFinding {
        check,
        span: span.clone(),
        excerpt: excerpt_of(text, span),
        reason: detail,
    }
}

/// The matched text, **drawn** so that what is invisible is visible.
///
/// Every character that a terminal would not draw becomes `<U+XXXX>`, and a
/// character that is drawn but is not printable becomes its own escape. The
/// point is that a person reading the excerpt can see **what is there** — a
/// finding about a bidi override that shows nothing is a finding nobody can
/// act on.
pub fn excerpt_of(text: &str, span: Range<usize>) -> String {
    let mut out = String::new();
    for c in text[span].chars() {
        match c {
            '\n' => out.push_str("<LF>"),
            '\r' => out.push_str("<CR>"),
            '\t' => out.push_str("<TAB>"),
            '\u{200B}'
            | '\u{200C}'
            | '\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{00A0}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}' => {
                out.push_str(&format!("<U+{:04X}>", c as u32));
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!("<U+{:04X}>", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bracket_is_wrapped_when_the_program_asked_for_it() {
        let modes = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        let bytes = bracket("ls", &modes);
        assert_eq!(bytes, b"\x1b[200~ls\x1b[201~".to_vec());
    }

    #[test]
    fn a_bracket_is_not_wrapped_when_the_program_did_not_ask() {
        let bytes = bracket("ls", &Modes::default());
        assert_eq!(bytes, b"ls".to_vec());
    }

    #[test]
    fn the_end_marker_is_stripped_from_the_payload() {
        let modes = Modes {
            bracketed_paste: true,
            ..Modes::default()
        };
        let bytes = bracket("a\x1b[201~b", &modes);
        assert_eq!(bytes, b"\x1b[200~ab\x1b[201~".to_vec());
    }

    #[test]
    fn a_crlf_becomes_one_carriage_return() {
        assert_eq!(normalise_newlines("a\r\nb"), "a\rb");
        assert_eq!(normalise_newlines("a\nb"), "a\rb");
        assert_eq!(normalise_newlines("a\rb"), "a\rb");
    }

    #[test]
    fn a_check_is_parsed_by_its_name() {
        assert_eq!(Check::parse("homograph"), Some(Check::Homograph));
        assert_eq!(Check::parse("nonsense"), None);
    }

    #[test]
    fn the_invisible_excerpt_shows_what_is_not_drawn() {
        let e = excerpt_of("a\u{202E}b", 0..4);
        assert!(e.contains("<U+202E>"), "{e}");
    }
}
