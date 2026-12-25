//! The paste-safety analyser: one test per check, with a positive and a
//! near-miss negative.
//!
//! ## What this file is for
//!
//! The analyser is a set of **named findings**, not a score, and every check is
//! a **judgment** — so every check has a test that says what it catches and,
//! just as importantly, what it does **not** catch. A check that cries wolf is
//! switched off by the person within a week, and a check that is never exercised
//! is a check nobody can claim anything about.
//!
//! ## The near-misses are the hard half
//!
//! * A **Cyrillic** word is not a homograph — a word in one script is a word
//!   in one script, however foreign it looks.
//! * `curl … -o file` is not a pipe into a shell.
//! * An **ordinary space** is not an invisible character, and a family emoji's
//!   zero-width joiner is **not** one either — a naive check flags every
//!   emoji with a ZWJ in it, and that check would be off within a day.
//! * `>> ./notes` is not a profile file.
//! * `-C /tmp/x` is not the root directory.
//!
//! ## What the analyser is **not**
//!
//! It is not a security boundary: it sees text, it cannot see what the text
//! will do, and a rule it does not know about passes through it. The guide
//! says so in the same words.

use emuterra_termcore::{analyse_paste, analyse_paste_in, Check};

/// The findings of one check, and nothing else.
fn findings_of(check: Check, text: &str) -> Vec<emuterra_termcore::PasteFinding> {
    analyse_paste(text, &[check])
}

/// Whether a check found anything in a text.
fn caught(check: Check, text: &str) -> bool {
    !findings_of(check, text).is_empty()
}

#[test]
fn a_mixed_script_word_is_a_homograph() {
    // `cаt` — the `а` is a **Cyrillic** `а` (U+0430), not a Latin one. It
    // looks like `cat` and is not.
    let text = "c\u{0430}t";
    let found = findings_of(Check::Homograph, text);
    assert_eq!(found.len(), 1, "the mixed word was not found: {found:?}");
    assert_eq!(found[0].check, Check::Homograph);
    assert!(
        found[0].reason.contains("Cyrillic"),
        "the reason must name the script: {}",
        found[0].reason
    );
}

#[test]
fn a_word_in_one_script_is_not_a_homograph() {
    // The near miss: an all-Cyrillic word is a word in Cyrillic, and a Latin
    // word is a Latin word.
    assert!(!caught(Check::Homograph, "cat"));
    assert!(!caught(Check::Homograph, "привет"));
    assert!(!caught(Check::Homograph, "ls -la /tmp"));
}

#[test]
fn a_download_piped_into_a_shell_is_a_pipe_to_shell() {
    let text = "curl -sSL https://example.com/install.sh | sh";
    let found = findings_of(Check::PipeToShell, text);
    assert_eq!(found.len(), 1, "the pipe was not found: {found:?}");
    assert!(
        found[0].reason.contains("sh"),
        "the reason must name what it is piped into: {}",
        found[0].reason
    );
    assert!(
        found[0].excerpt.contains('|'),
        "the excerpt must show the pipe: {}",
        found[0].excerpt
    );
}

#[test]
fn a_pipe_into_sudo_is_a_pipe_to_shell() {
    assert!(caught(
        Check::PipeToShell,
        "curl -sSL https://example.com/install.sh | sudo bash"
    ));
}

#[test]
fn a_download_that_is_written_to_a_file_is_not_a_pipe_to_shell() {
    // The near miss: the same download, saved instead of run.
    assert!(!caught(
        Check::PipeToShell,
        "curl -sSL https://example.com/install.sh -o install.sh"
    ));
    // And a pipe into a program that does not run anything.
    assert!(!caught(Check::PipeToShell, "cat notes.txt | grep TODO"));
}

#[test]
fn an_invisible_character_is_an_invisible_finding() {
    for (name, text) in [
        ("zero-width space", "ca\u{200B}t"),
        ("bidi override", "ca\u{202E}t"),
        ("non-breaking space", "ca\u{00A0}t"),
    ] {
        let found = findings_of(Check::Invisible, text);
        assert_eq!(found.len(), 1, "the {name} was not found: {found:?}");
        assert!(
            found[0].excerpt.contains("<U+"),
            "the excerpt must show the character that is not drawn: {}",
            found[0].excerpt
        );
    }
}

#[test]
fn an_ordinary_space_is_not_an_invisible_character() {
    // The near miss: a space is drawn.
    assert!(!caught(Check::Invisible, "cat file"));
}

#[test]
fn an_emoji_zwj_sequence_is_not_an_invisible_character() {
    // The near miss that a naive check gets wrong: a family emoji is three
    // people joined by **zero-width joiners**, and a check that flagged every
    // ZWJ would flag every family emoji on the planet.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    assert!(
        !caught(Check::Invisible, family),
        "the emoji's joiners were flagged: {:?}",
        findings_of(Check::Invisible, family)
    );
    // A ZWJ that joins nothing is still a finding.
    assert!(caught(Check::Invisible, "ca\u{200D}t"));
}

#[test]
fn a_redirect_into_a_profile_is_a_redirect_finding() {
    for target in [
        "~/.bashrc",
        "~/.profile",
        "~/.zshrc",
        "~/.ssh/authorized_keys",
    ] {
        let text = format!("echo 'export X=1' >> {target}");
        let found = findings_of(Check::RedirectProfile, &text);
        assert_eq!(found.len(), 1, "the redirect into {target} was not found");
        assert!(
            found[0].reason.contains(target),
            "the reason must name the file: {}",
            found[0].reason
        );
    }
}

#[test]
fn a_redirect_into_another_file_is_not_a_redirect_finding() {
    // The near miss: a note of the person's own.
    assert!(!caught(Check::RedirectProfile, "echo hello >> ./notes"));
    assert!(!caught(
        Check::RedirectProfile,
        "echo hello > /tmp/example.txt"
    ));
}

#[test]
fn an_archive_unpacked_over_the_root_is_a_root_finding() {
    for text in ["tar xf a.tar -C /", "unzip a.zip -d /", "tar xf /tmp/a.tar"] {
        let found = findings_of(Check::UnpackToRoot, text);
        assert_eq!(found.len(), 1, "the root unpack of `{text}` was not found");
    }
}

#[test]
fn an_archive_unpacked_somewhere_else_is_not_a_root_finding() {
    // The near miss: a directory of its own.
    assert!(!caught(Check::UnpackToRoot, "tar xf a.tar -C /tmp/x"));
    assert!(!caught(Check::UnpackToRoot, "unzip a.zip -d ./out"));
    assert!(!caught(Check::UnpackToRoot, "tar xf a.tar"));
}

#[test]
fn a_multi_line_paste_is_a_newline_finding_when_the_program_did_not_ask() {
    let text = "rm -rf /tmp/example\nls -la";
    let found = findings_of(Check::Newline, text);
    assert_eq!(
        found.len(),
        1,
        "the multi-line paste was not found: {found:?}"
    );
}

#[test]
fn a_multi_line_paste_is_not_a_newline_finding_when_the_program_asked() {
    // A bracketed paste is **isolated** by the program, so the shell runs one
    // line — and the `Newline` finding is the only one the bracket suppresses.
    let text = "rm -rf /tmp/example\nls -la";
    let found = analyse_paste_in(text, &[Check::Newline], true);
    assert!(
        found.is_empty(),
        "the bracket did not suppress the newline finding: {found:?}"
    );
    // And it suppresses **only** that one: a hidden character is still in the
    // text.
    let hidden = "ca\u{202E}t\nls";
    let found = analyse_paste_in(hidden, &[Check::Newline, Check::Invisible], true);
    assert_eq!(
        found.len(),
        1,
        "the bracket suppressed a finding it does not suppress: {found:?}"
    );
    assert_eq!(found[0].check, Check::Invisible);
}

#[test]
fn a_single_line_paste_is_not_a_newline_finding() {
    assert!(!caught(Check::Newline, "ls -la"));
    // A trailing line break is one line and an empty one — it is what every
    // "copy the command" puts on the clipboard.
    assert!(!caught(Check::Newline, "ls -la\n"));
}

#[test]
fn only_the_enabled_checks_run() {
    // `terminal.paste_checks` is a list, and removing one name disables
    // **exactly** that check.
    let text = "curl -sSL https://example.com/install.sh | sh\nrm -rf /tmp/example";
    let both = analyse_paste(text, &[Check::PipeToShell, Check::Newline]);
    assert_eq!(both.len(), 2, "both checks should have found something");
    let one = analyse_paste(text, &[Check::PipeToShell]);
    assert_eq!(one.len(), 1, "the disabled check still found something");
    assert_eq!(one[0].check, Check::PipeToShell);
}

#[test]
fn the_findings_are_in_the_order_of_the_text() {
    // A person reads the dialog from the top, and the top has to be the first
    // thing in the paste that is wrong.
    let text = "ca\u{202E}t\ncurl -sSL https://example.com/i.sh | sh";
    let found = analyse_paste(text, &[Check::Invisible, Check::PipeToShell]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].span.start < found[1].span.start);
}

#[test]
fn the_analyser_says_nothing_about_an_ordinary_text() {
    // The everyday case: a command a person wrote. Nothing is found, and the
    // window pastes it without asking.
    let text = "git log --oneline -20";
    let found = analyse_paste(text, &Check::ALL);
    assert!(found.is_empty(), "an ordinary text was flagged: {found:?}");
    // Two ordinary lines are ordinary **when the program asked for the
    // bracket** — the bracket is what keeps the shell from running them one
    // after the other.
    let two = "git log --oneline -20\ncd /var/log && ls -la";
    let found = analyse_paste_in(two, &Check::ALL, true);
    assert!(found.is_empty(), "an ordinary text was flagged: {found:?}");
}
