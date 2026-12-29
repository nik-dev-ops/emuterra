//! **URLs in the terminal**.
//!
//! *"URLs underlined by default, Ctrl+click opens"*. The underline is the
//! highlighter's **Underline slot** (the `Url` matcher lands there), and this
//! module is the other half: what the pointer does over a URL, and what a click
//! on one opens.
//!
//! ## What this module is
//!
//! Three things, and nothing else:
//!
//! * **the rule** — which gesture opens a URL, and what may be opened at all;
//! * **the bound** — how long a URL may be before it is refused;
//! * **the door** — a trait the operating system is behind, so a test never
//!   launches anything.
//!
//! ## What it is **not**
//!
//! It does not know what a URL *is*. That is
//! [`emuterra_termcore::url`]'s job — the same rules the highlighter's `Url`
//! matcher uses, so the text that is underlined and the text that opens are
//! the same string.
//!
//! ## `none` means **never**
//!
//! `terminal.url_open_modifier` is `ctrl` or `none`, and **`none` means a URL
//! is never opened**. It does **not** mean "opened without a modifier": a
//! plain click in a terminal is a **selection**, and a terminal that opened a
//! browser when somebody clicked to copy a word would be fighting the person
//! using it. The value list has no "no modifier" in it, and that is the
//! reason.

use std::sync::Arc;

use emuterra_session::tr;
use emuterra_termcore::url as termurl;

/// The longest URL that is handed to the operating system, in **characters**.
///
/// ## Why a constant and not a setting
///
/// The number is 2048 characters: longer than any URL a person reads in a
/// terminal, and short enough that a line of 100 000 characters cannot put a
/// megabyte on a command line.
pub const MAX_URL_LEN: usize = emuterra_viewmodel::url_open::MAX_URL_LEN;

/// The modifier a URL needs to be opened by a click.
///
/// `terminal.url_open_modifier` in the schema; the two values are
/// [`emuterra_session::defaults::URL_OPEN_MODIFIERS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlOpenModifier {
    /// `Ctrl`+click opens the URL.
    Ctrl,
    /// A URL is **never** opened.
    None,
}

impl UrlOpenModifier {
    /// Every value, in the schema's order.
    pub const ALL: [UrlOpenModifier; 2] = [UrlOpenModifier::Ctrl, UrlOpenModifier::None];

    /// The name as the settings file spells it.
    pub const fn name(self) -> &'static str {
        match self {
            UrlOpenModifier::Ctrl => "ctrl",
            UrlOpenModifier::None => "none",
        }
    }

    /// The value the settings file names, or `None` when it names none of them.
    ///
    /// `None` rather than a default: `Settings::load` **warns** about an
    /// out-of-enum value and keeps the previous one, so a value that reaches
    /// here is already valid — and a fallback here would hide a second source
    /// of the same truth.
    pub fn parse(raw: &str) -> Option<UrlOpenModifier> {
        match raw {
            "ctrl" => Some(UrlOpenModifier::Ctrl),
            "none" => Some(UrlOpenModifier::None),
            _ => None,
        }
    }

    /// The modifier the settings ask for.
    pub fn from_settings(settings: &emuterra_session::Settings) -> UrlOpenModifier {
        emuterra_termcore::url::set_file_links_allowed(
            settings.bool_or_default("terminal.url_allow_file"),
        );
        UrlOpenModifier::parse(settings.str_or_default("terminal.url_open_modifier"))
            .unwrap_or(UrlOpenModifier::Ctrl)
    }
}

/// Does this gesture open a URL?
///
/// The **whole** rule, and it is two lines because the rule is two lines:
/// `Ctrl` needs the `Ctrl` key held, and `none` needs nothing because it
/// means never.
pub fn opens(modifier: UrlOpenModifier, ctrl: bool) -> bool {
    emuterra_viewmodel::url_open::opens(shared_modifier(modifier), ctrl)
}

/// What a click on a URL is going to do, **before** anything is launched.
///
/// The verdict is a value and not an action, because the decision and the
/// launch are two things: a test can ask what a click *would* do without
/// anything being launched at all, and the window can put the refusal on the
/// status strip without having started a process to find out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The gesture opens nothing: the modifier is not held, the modifier is
    /// `none`, or there is no URL under the pointer.
    NotOpenable,
    /// The URL is **refused**, with the reason the status strip shows.
    Refused(String),
    /// The URL may be handed to the operating system.
    Open(String),
}

/// The punctuation of the sentence a URL sits in, trimmed before the URL is
/// handed to the operating system.
///
/// `).,;:` — the closing bracket, the comma, the semicolon, the colon — and
/// a closing quote, because a URL in a quoted string is a common case and a
/// trailing quote in a command line is not a URL anybody meant.
///
/// ## Why the underline keeps them and the opener does not
///
/// The **opener** is ours, and the operating system is given the URL without
/// the sentence's punctuation: `http://example.com/x` is a URL and
/// `http://example.com/x).` is a URL with a full stop and a bracket on the
/// end, and no browser wants the second one.
pub const TRAILING_PUNCTUATION: &[char] = emuterra_viewmodel::url_open::TRAILING_PUNCTUATION;

/// The URL as the operating system should be given it.
///
/// The trailing punctuation of the sentence is trimmed; the rest of the URL
/// is **exactly** what the highlighter underlined.
pub fn for_the_opener(url: &str) -> &str {
    emuterra_viewmodel::url_open::for_the_opener(url)
}

/// What a click on `url` would do.
///
/// `url` is `None` when there is no URL under the pointer — the pointer is
/// over ordinary text, or over nothing at all.
pub fn verdict(modifier: UrlOpenModifier, ctrl: bool, url: Option<&str>) -> Verdict {
    map_shared(emuterra_viewmodel::url_open::verdict(
        shared_modifier(modifier),
        ctrl,
        url,
    ))
}

fn shared_modifier(modifier: UrlOpenModifier) -> emuterra_viewmodel::url_open::UrlOpenModifier {
    match modifier {
        UrlOpenModifier::Ctrl => emuterra_viewmodel::url_open::UrlOpenModifier::Ctrl,
        UrlOpenModifier::None => emuterra_viewmodel::url_open::UrlOpenModifier::None,
    }
}
fn map_shared(verdict: emuterra_viewmodel::url_open::Verdict) -> Verdict {
    match verdict {
        emuterra_viewmodel::url_open::Verdict::NotOpenable => Verdict::NotOpenable,
        emuterra_viewmodel::url_open::Verdict::Refused(reason) => Verdict::Refused(reason),
        emuterra_viewmodel::url_open::Verdict::Open(url) => Verdict::Open(url),
    }
}

/// What a click on a **target** would do — a URL found in the text or a link
/// a program opened (`OSC 8`).
///
/// ## Why the two are not the same question
///
/// A URL found in the text is **text**: the sentence's punctuation may be part
/// of it, and the program never said anything about it. A link is a **target
/// the program named**, and it is opened exactly as it was written — a
/// trailing bracket in an `OSC 8` URI is part of the URI.
///
/// ## The three rules a link adds
///
/// 1. **The text may not be the only thing a person trusts.** A link whose
///    visible text names another host than its target is the phishing shape,
///    and it is **refused with both of them named** — the person is told, and
///    nothing is opened.
/// 2. **A `file:` link may only name this session's own machine.** A path on
///    another machine is not a path this session may open.
/// 3. **The scheme allow-list is the same one.** `url::scheme_is_allowed` is
///    the list, and a link is not a second list.
pub fn verdict_for_target(
    modifier: UrlOpenModifier,
    ctrl: bool,
    target: Option<&termurl::Target>,
    session_host: Option<&str>,
) -> Verdict {
    map_shared(emuterra_viewmodel::url_open::verdict_for_target(
        shared_modifier(modifier),
        ctrl,
        target,
        session_host,
    ))
}

/// What a click on a **link** would do.
///
/// The link's own URL is used as it was written: the program named it, and
/// trimming the end of it would be trimming the program's own words.
/// The text the status bar shows for a target.
///
/// A URL is shown as it is. A link is shown as its **target** — and as
/// **both** when the text the person sees names another host, because that is
/// the one case where the text alone is not enough.
pub fn hover_text(target: &termurl::Target) -> String {
    emuterra_viewmodel::url_open::hover_text(target)
}

/// The door the operating system is behind.
///
/// ## Why a trait
///
/// Because a test must never launch anything: `xdg-open` on a machine with a
/// browser installed would open a window, and a test suite that opens windows
/// is a test suite that fails on somebody's machine. A test installs its own
/// implementation and asks what it was asked to open.
pub trait UrlOpener: Send + Sync {
    /// Hands the URL to the operating system.
    ///
    /// The `Err` is a **sentence for the status strip**, not a debug string:
    /// it is what a person reads when the browser did not come up.
    fn open(&self, url: &str) -> Result<(), String>;
}

/// The operating system's own opener.
///
/// `xdg-open` on Linux, `open` on macOS and `ShellExecuteW` on Windows — the
/// three answers to "what opens a URL here", and each of them is the one the
/// platform documents.
pub struct SystemOpener;

impl UrlOpener for SystemOpener {
    fn open(&self, url: &str) -> Result<(), String> {
        platform_open(url)
    }
}

/// A opener that opens nothing, and says why.
///
/// It is the **default** in the window: a window that has not been given an
/// opener does not launch anything, and the reason is on the status strip.
/// The shipped binary installs [`SystemOpener`] in `main.rs`, and
/// `tests/main_wiring.rs` checks that it does — a feature that is wired in
/// the library and forgotten in the binary is a feature that does nothing.
pub struct NoOpener;

impl UrlOpener for NoOpener {
    fn open(&self, _url: &str) -> Result<(), String> {
        Err(tr!("urls.no-url-opener"))
    }
}

/// The opener the window holds.
///
/// An `Arc`, because the window is handed one and the tests hand theirs, and
/// a `Box` would make the window the only owner of something a test may want
/// to look at afterwards.
pub type SharedOpener = Arc<dyn UrlOpener>;

/// The door the operating system is behind for a **file on this machine**.
///
/// ## Why a sibling trait and not `UrlOpener` with a `file:` URL
///
/// Because a path is not a URL, and turning one into the other would be a
/// second answer to a question the operating system has already answered:
/// `xdg-open`, `open` and `ShellExecuteW` all take a **path** and open it with
/// whatever handles it. A `file://` URL would have to be percent-encoded, and
/// a Windows path (`C:\Users\…`) is not a URL until something rewrites it —
/// and the rewrite would be a rule of ours, with its own corner cases, for a
/// job the platform does better.
///
/// The scheme allow-list ([`emuterra_termcore::url::scheme_is_allowed`]) does
/// allow `file`, and it is **not** the rule here: that list is about what a
/// **remote program** may ask this terminal to open, and a `file:` link is
/// held to the extra rule that it may only name **this session's own machine**
/// (see [`verdict_for_target`]). A file of the person's own configuration is on
/// this machine by definition, and the rule that exists for a remote link would
/// be a rule with nothing to protect.
///
/// The trait is here and not in the diagnostics panel because a test must never
/// launch anything: the panel's test installs its own implementation and asks
/// what it was asked to open.
pub trait FileOpener: Send + Sync {
    /// Hands the path to the operating system.
    ///
    /// The `Err` is a **sentence for the status strip**, not a debug string.
    fn open_file(&self, path: &std::path::Path) -> Result<(), String>;
}

/// The operating system's own file opener.
///
/// The three answers to "what opens a file here", and each of them is the one
/// the platform documents — the same three [`SystemOpener`] uses for a URL,
/// because they are the same three programs.
pub struct SystemFileOpener;

impl FileOpener for SystemFileOpener {
    fn open_file(&self, path: &std::path::Path) -> Result<(), String> {
        platform_open_path(path)
    }
}

/// The operating system's own sound for the terminal bell (Windows only).
pub fn system_bell() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            #[link_name = "MessageBeep"]
            fn message_beep(kind: u32) -> i32;
        }
        // SAFETY: MessageBeep is a process-independent Win32 API with no
        // pointer arguments; the system chooses the configured sound.
        unsafe {
            message_beep(u32::MAX);
        }
    }
}

/// A file opener that opens nothing, and says why.
///
/// The **default** in the window: a window that has not been given an opener
/// does not launch anything, and the reason is on the status strip.
pub struct NoFileOpener;

impl FileOpener for NoFileOpener {
    fn open_file(&self, _path: &std::path::Path) -> Result<(), String> {
        Err(tr!("urls.no-file-opener"))
    }
}

/// The file opener the window holds.
///
/// An `Arc`, for the reason [`SharedOpener`] is one.
pub type SharedFileOpener = Arc<dyn FileOpener>;

/// Whether a `ShellExecuteW` result means "no program is registered for this
/// file" — `SE_ERR_NOASSOC` (31) — and the plain editor should open it.
pub fn needs_plain_editor(code: isize) -> bool {
    code == 31
}

/// Linux and the other unices: `xdg-open`.
#[cfg(all(unix, not(target_os = "macos")))]
fn platform_open_path(path: &std::path::Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("urls.xdg-open-not-started", "why" => &e.to_string()))
}

/// macOS: `open`.
#[cfg(target_os = "macos")]
fn platform_open_path(path: &std::path::Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    Command::new("open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("urls.open-not-started", "why" => &e.to_string()))
}

/// Windows: `ShellExecuteW` with the **path**.
///
/// The same call [`SystemOpener`] makes, and the same reasoning: a command
/// line is parsed by a shell, and a path with a space in it is not a command
/// line anybody should be assembling.
#[cfg(windows)]
fn platform_open_path(path: &std::path::Path) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let text = path.to_string_lossy();
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the same argument as `platform_open`'s — a NUL-terminated UTF-16
    // string that lives for the whole call, and nulls for everything the API
    // may write through (it writes through none of them).
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (code as isize) > 32 {
        Ok(())
    } else if needs_plain_editor(code as isize) {
        // **No program is registered for the file's extension** (a `.conf`, a
        // file with no extension): the shell refuses with `SE_ERR_NOASSOC`. A
        // file the person asked to *edit* is text in practice, and every
        // Windows has Notepad, so the copy opens there instead of failing.
        // `sftp.editor` still wins when it is set.
        std::process::Command::new("notepad.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| tr!("urls.open-not-started", "why" => &e.to_string()))
    } else {
        Err(tr!(
            "urls.windows-refused-the-file",
            "code" => &(code as isize).to_string()
        ))
    }
}

/// Linux and the other unices: `xdg-open`.
#[cfg(all(unix, not(target_os = "macos")))]
fn platform_open(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    Command::new("xdg-open")
        .arg(url)
        // The browser is **not** the terminal's child: it must not inherit the
        // terminal's standard streams, or what it prints lands in the shell a
        // person is reading.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("urls.xdg-open-not-started", "why" => &e.to_string()))
}

/// macOS: `open`.
#[cfg(target_os = "macos")]
fn platform_open(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("urls.open-not-started", "why" => &e.to_string()))
}

/// Windows: `ShellExecuteW`.
///
/// The platform's own answer, and the reason it is not `cmd /c start`: a
/// command line is parsed by a **shell**, and a URL is a thing a shell
/// interprets. `ShellExecuteW` takes the URL as a string and hands it to the
/// registered handler.
#[cfg(windows)]
fn platform_open(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // The wide string, with the NUL the API wants.
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `ShellExecuteW` is given a NUL-terminated UTF-16 string that
    // lives for the whole call, a null window handle (the shell's own default
    // owner) and null operation, parameters and directory — which is what
    // "open this file with whatever handles it" means. The call cannot write
    // through any of the pointers it is given, and it cannot keep them: the
    // API copies what it needs before it returns.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Anything at or below 32 is an **error code**, not a handle: the API
    // documents 32 as "the shell could not be started".
    if (code as isize) > 32 {
        Ok(())
    } else {
        Err(tr!(
            "urls.windows-refused-the-url",
            "code" => &(code as isize).to_string()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_no_association_falls_back_to_the_plain_editor() {
        assert!(needs_plain_editor(31));
        for code in [0, 2, 3, 5, 8, 26, 27, 28, 29, 30, 32] {
            assert!(!needs_plain_editor(code), "code {code}");
        }
    }

    #[test]
    fn ctrl_needs_the_ctrl_key_and_none_never_opens() {
        assert!(opens(UrlOpenModifier::Ctrl, true));
        assert!(!opens(UrlOpenModifier::Ctrl, false));
        assert!(!opens(UrlOpenModifier::None, true));
        assert!(!opens(UrlOpenModifier::None, false));
    }

    #[test]
    fn the_two_values_are_the_schema_s_two_values() {
        let names: Vec<&str> = UrlOpenModifier::ALL.iter().map(|m| m.name()).collect();
        assert_eq!(
            names,
            emuterra_session::defaults::URL_OPEN_MODIFIERS.to_vec()
        );
    }

    #[test]
    fn a_plain_click_never_opens_anything() {
        // The rule the key's description promises: `none` is "never", and a
        // plain click is a selection.
        let v = verdict(UrlOpenModifier::None, false, Some("https://example.com"));
        assert_eq!(v, Verdict::NotOpenable);
    }

    #[test]
    fn a_url_is_opened_when_the_modifier_is_held() {
        let v = verdict(UrlOpenModifier::Ctrl, true, Some("https://example.com/a"));
        assert_eq!(v, Verdict::Open("https://example.com/a".to_string()));
    }

    #[test]
    fn a_scheme_that_is_not_one_of_the_four_is_refused() {
        let v = verdict(UrlOpenModifier::Ctrl, true, Some("gopher://example.com"));
        match v {
            Verdict::Refused(reason) => assert!(reason.contains("gopher"), "{reason}"),
            other => panic!("{other:?}"),
        }
        // And a text that is not a URL at all.
        let v = verdict(UrlOpenModifier::Ctrl, true, Some("javascript:alert(1)"));
        match v {
            Verdict::Refused(reason) => assert!(reason.contains("http"), "{reason}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_url_longer_than_the_bound_is_refused_with_a_note() {
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL_LEN));
        let v = verdict(UrlOpenModifier::Ctrl, true, Some(&long));
        match v {
            Verdict::Refused(reason) => assert!(reason.contains("limit"), "{reason}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_url_at_the_bound_is_opened() {
        let at = format!("https://example.com/{}", "a".repeat(MAX_URL_LEN - 20));
        assert_eq!(at.chars().count(), MAX_URL_LEN);
        assert_eq!(
            verdict(UrlOpenModifier::Ctrl, true, Some(&at)),
            Verdict::Open(at.clone())
        );
    }

    #[test]
    fn the_sentences_punctuation_is_trimmed_before_the_url_is_opened() {
        // The **underline** keeps the punctuation.
        let v = verdict(UrlOpenModifier::Ctrl, true, Some("http://example.com/x)."));
        assert_eq!(v, Verdict::Open("http://example.com/x".to_string()));
        assert_eq!(
            for_the_opener("http://example.com/x)."),
            "http://example.com/x"
        );
        assert_eq!(
            for_the_opener("http://example.com/x\","),
            "http://example.com/x"
        );
        // And a URL that is nothing but punctuation is not emptied into
        // something that looks like a URL.
        assert_eq!(for_the_opener("http://"), "http://");
    }
}
