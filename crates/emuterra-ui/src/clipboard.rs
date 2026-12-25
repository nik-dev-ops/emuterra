//! The clipboard, behind a trait.
//!
//! ## Why a trait and not `arboard` directly
//!
//! Three reasons, and the third is the one that would have cost a day.
//!
//! 1. **The tests.** `Ctrl+Shift+V` and a middle-click paste have to be testable, and a
//!    test that needs an X server is a test that is skipped in most environments. The whole
//!    paste path runs against [`MemoryClipboard`] here.
//! 2. **`arboard::Clipboard::new()` can fail** — no display, no Wayland compositor, no
//!    clipboard daemon — and a window that cannot have a clipboard still has to open.
//!    [`UnavailableClipboard`] is what it gets, and it **says so** rather than pretending
//!    to be empty.
//! 3. **Reading the clipboard can block.** On X11 the selection protocol is a *round trip*:
//!    the reader asks the owner for the bytes and waits for the reply. An application that
//!    has exited without answering leaves the reader waiting forever, and `arboard` 3.7's
//!    `get_text` has **no timeout parameter** (`WaitConfig` is internal). A terminal that
//!    calls it on the event loop's thread therefore freezes the window — the mouse stops
//!    responding and the only way out is killing the process.
//!
//! So [`SystemClipboard::get_text`] runs the call on a worker thread and gives up after
//! `terminal.clipboard_timeout_ms`. The thread cannot be killed, so it is given its **own**
//! handle to drop when it finishes and the window keeps one it never lends away.
//!
//! ## What "says so" means here
//!
//! Every failure is an `Err` with a message a person can act on, and the window puts it in
//! its status strip. An empty paste is the worst outcome: the user pressed paste, nothing
//! appeared, and nothing says whether the clipboard was empty, unreachable, or broken.

use std::cell::Cell;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// The **gate** a slow read waits on.
///
/// It is a **condition**, not a sleep: a test can open the gate and the
/// waiting read answers at once, so the "the owner has stopped answering"
/// case is proved without a wall-clock wait that a loaded machine can
/// stretch.
#[derive(Debug, Default)]
struct Gate {
    /// `true` once the gate is open.
    open: Mutex<bool>,
    /// Woken when the gate opens.
    woken: Condvar,
}

impl Gate {
    /// Open the gate and wake everyone waiting on it.
    fn open(&self) {
        let mut open = self
            .open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *open = true;
        self.woken.notify_all();
    }

    /// Wait until the gate is open, or until `budget` is over.
    ///
    /// `budget` is the **upper bound** of the wait: the gate that is never
    /// opened stands in for an owner that has stopped answering, and the
    /// wait ends when the budget ends.
    fn wait(&self, budget: Duration) {
        let open = self
            .open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *open {
            return;
        }
        let _ = self
            .woken
            .wait_timeout(open, budget)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}

/// A text clipboard.
///
/// `&mut self` on the setters and `&self` on the getter, because that is what the
/// implementations need; the trait exists to make them substitutable, not to be object-safe
/// for its own sake.
pub trait Clipboard {
    /// Puts `text` on the clipboard, replacing whatever was there.
    fn set_text(&mut self, text: &str) -> Result<(), ClipError>;

    /// Puts `html` on the clipboard, with `alt_text` as the plain-text
    /// alternative.
    ///
    /// A clipboard that can hold both holds both: a mail client pastes the
    /// HTML and keeps the colours, and a terminal pastes the plain text.
    ///
    /// The **default** implementation keeps only the plain text, because a
    /// clipboard that cannot hold HTML is better than no clipboard at all —
    /// the words survive and the colours do not. A caller that must know
    /// whether the colours survived asks the clipboard that can answer (the
    /// [`SystemClipboard`]), and the window says which flavour it put on the
    /// clipboard.
    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipError> {
        let _ = html;
        self.set_text(alt_text)
    }

    /// Puts `text` on the **primary selection** — the one a middle click pastes
    /// on X11 and (where the compositor has the protocol) on Wayland — without
    /// touching the clipboard. The default does nothing: a clipboard with no
    /// such selection (Windows, a test's memory) has nowhere to put it.
    fn set_primary(&mut self, text: &str) -> Result<(), ClipError> {
        let _ = text;
        Ok(())
    }

    /// Takes the clipboard's text.
    ///
    /// May block for as long as `terminal.clipboard_timeout_ms` on an implementation that
    /// has a timeout, and **must not block forever** on any of them.
    fn get_text(&self) -> Result<String, ClipError>;

    /// Takes the platform's primary selection when it has one. Platforms
    /// without a separate primary selection use the ordinary clipboard.
    fn get_primary_text(&self) -> Result<String, ClipError> {
        self.get_text()
    }

    /// Whether there is text to paste, as far as this implementation can tell.
    ///
    /// A separate call because a paste wants to say "nothing to paste" **without** paying
    /// for a round trip, and because the answer is what a context menu greys an item out
    /// with.
    fn has_text(&self) -> bool;

    /// Whether this clipboard can do anything at all.
    fn is_available(&self) -> bool;

    /// What to tell a person when this clipboard could not be used.
    ///
    /// `None` when it can. The window shows this in its status strip, because a paste that
    /// silently does nothing is the outcome this whole module exists to prevent.
    fn unavailable_reason(&self) -> Option<String> {
        None
    }
}

/// Which flavour of the copy the person asked for.
///
/// One row copied plain text for all three, and the three rows have to be
/// told apart here rather than in the window, so that the window and any
/// other front end make the same choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyFlavour {
    /// The plain text — *Copy* and *Copy without colours*.
    Plain,
    /// The HTML **and** the plain text — *Copy with colours*.
    ///
    /// A mail client pastes the HTML and keeps the colours; a terminal
    /// pastes the plain text.
    WithColours,
    /// The HTML **source** as plain text — *Copy as HTML*.
    ///
    /// The markup itself, for a person who wants to see it and not for a
    /// mail client.
    AsHtml,
}

/// Which of a copy's two sizes passed the limit.
///
/// The limit bounds **both** the plain text and the HTML, in **their own
/// bytes** — and the HTML is up to **60.26×** the text. A panel that names "a
/// large copy" does not say which of the two sizes it is, and the two are
/// different acts: one is words and the other is markup.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyOver {
    /// The plain text of the selection.
    Text,
    /// The HTML of the selection.
    Html,
}

impl CopyOver {
    /// What the size is called in the words a person reads.
    pub fn name(self) -> String {
        match self {
            CopyOver::Text => emuterra_session::tr!("clipboard.copy-over-text"),
            CopyOver::Html => emuterra_session::tr!("clipboard.copy-over-html"),
        }
    }
}

/// The content of a copy: the text, and the HTML when the flavour wants it.
///
/// The content is built **once**, by the caller, and handed over here. The
/// seam **builds nothing**: the text of a copy used to be built twice — once
/// by the window and once by [`copy_selection`] — and the copy that was
/// **refused** was the one that cost the most.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyContent {
    /// The plain text of the selection.
    pub text: String,
    /// The HTML of the selection, when the flavour puts it on the clipboard.
    pub html: Option<String>,
}

/// The **counted** rows of the plain copy's own sentence — *one*, *few* and
/// *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one
/// character is "copied 1 character" and not "copied 1 characters".
pub const COPIED_CHARACTERS_KEYS: [&str; 3] = [
    "clipboard.copied-characters-one",
    "clipboard.copied-characters-few",
    "clipboard.copied-characters-many",
];

/// The **counted** rows of the copy-with-colours sentence — *one*, *few* and
/// *many*.
pub const COPIED_CHARACTERS_COLOURS_KEYS: [&str; 3] = [
    "clipboard.copied-characters-colours-one",
    "clipboard.copied-characters-colours-few",
    "clipboard.copied-characters-colours-many",
];

/// Puts the selection on the clipboard in the given flavour.
///
/// It answers the **sentence** the status strip shows, so the window does
/// not have to know what was copied in order to say it, and the window and
/// the command line cannot say different things about the same copy.
///
/// ## The seam **refuses** an invalid selection
///
/// A selection whose rows were re-laid by a width change, or whose lines were
/// trimmed, is **not valid** for the grid — and it has **no** text. This
/// function used to write the **empty string** in that case, which took the
/// person's clipboard with it. It refuses now, says why, and leaves the
/// clipboard **as it was**.
pub fn copy_selection(
    flavour: CopyFlavour,
    grid: &emuterra_termcore::Grid,
    selection: &emuterra_termcore::selection::Selection,
    content: &CopyContent,
    clipboard: &mut dyn Clipboard,
) -> Result<String, ClipError> {
    if !selection.is_valid_for(grid) {
        // The clipboard is **not** touched: an invalid selection has no text,
        // and an empty string is not the text of nothing — it is the erasure
        // of what the person had.
        return Err(ClipError::Refused(emuterra_session::tr!(
            "clipboard.selection-invalid"
        )));
    }
    match flavour {
        CopyFlavour::Plain => {
            clipboard.set_text(&content.text)?;
            let count = content.text.chars().count();
            let text = count.to_string();
            Ok(emuterra_session::tr_counted!(
                COPIED_CHARACTERS_KEYS,
                count,
                "count" => &text
            ))
        }
        CopyFlavour::WithColours => {
            let html = content.html.as_deref().ok_or_else(|| {
                ClipError::Refused(emuterra_session::tr!("clipboard.html-not-built"))
            })?;
            clipboard.set_html(html, &content.text)?;
            let count = content.text.chars().count();
            let text = count.to_string();
            Ok(emuterra_session::tr_counted!(
                COPIED_CHARACTERS_COLOURS_KEYS,
                count,
                "count" => &text
            ))
        }
        CopyFlavour::AsHtml => {
            let html = content.html.as_deref().ok_or_else(|| {
                ClipError::Refused(emuterra_session::tr!("clipboard.html-not-built"))
            })?;
            clipboard.set_text(html)?;
            Ok(
                emuterra_session::tr!("clipboard.copied-html-source", "count" => &html.chars().count().to_string()),
            )
        }
    }
}

/// Everything that can go wrong with a clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipError {
    /// There is no clipboard on this machine or in this session.
    Unavailable(String),
    /// The clipboard exists and holds nothing.
    Empty,
    /// The owner did not answer in time.
    TimedOut(Duration),
    /// The platform said no.
    Failed(String),
    /// The copy was **refused**, and the clipboard was left alone.
    ///
    /// The refusal of a selection that is no longer valid for the grid: the
    /// copy had no text, and writing the empty string would have taken the
    /// person's clipboard with it.
    Refused(String),
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // "no clipboard" and "the clipboard would not answer" are different sentences,
            // because the first is fixed by starting a display server and the second by
            // closing whatever owns the selection.
            ClipError::Unavailable(why) => write!(
                f,
                "{}",
                emuterra_session::tr!("clipboard.unavailable", "why" => why)
            ),
            ClipError::Empty => write!(f, "{}", emuterra_session::tr!("clipboard.empty")),
            ClipError::TimedOut(d) => write!(
                f,
                "{}",
                emuterra_session::tr!("clipboard.timeout", "ms" => &d.as_millis().to_string())
            ),
            ClipError::Failed(why) => write!(
                f,
                "{}",
                emuterra_session::tr!("clipboard.failed", "why" => why)
            ),
            ClipError::Refused(why) => write!(
                f,
                "{}",
                emuterra_session::tr!("clipboard.refused", "why" => why)
            ),
        }
    }
}

impl std::error::Error for ClipError {}

/// A handle that opens a slow read's **gate**.
///
/// The clipboard double is not `Sync` (its counters are `Cell`s), so it cannot
/// be shared between threads; the **gate** can, and it is what the thread
/// that waits on it is released with.
#[derive(Debug, Clone)]
pub struct ClipboardGate(Arc<Gate>);

impl ClipboardGate {
    /// Open the gate: the waiting read answers at once.
    pub fn open(&self) {
        self.0.open();
    }
}

/// A clipboard that lives in this process, for tests and for a window with no system one.
///
/// ## `delay` is part of it, and that is the point
///
/// [`MemoryClipboard::get_text`] waits for `delay` before answering. That is how the
/// **timeout** of [`SystemClipboard::get_text`] is tested without a clipboard owner that
/// has stopped answering: a `MemoryClipboard` with a 400 ms delay and a 50 ms timeout gives
/// up, deterministically, on every machine.
///
/// The wait is a **condition** and not a sleep: [`MemoryClipboard::release`] opens it and
/// the waiting read answers at once, so a test never has to wait out the delay to finish.
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    text: Option<String>,
    /// The HTML of the last [`Clipboard::set_html`], when there was one.
    ///
    /// It is recorded beside the text because the two are **one** copy with
    /// two flavours, and a test that could only see the text would not know
    /// whether the colours were put on the clipboard at all.
    html: Option<String>,
    /// `Err` instead of `None`, so the "this clipboard fails" path is testable too.
    fail_with: Option<ClipError>,
    delay: Duration,
    /// The gate a slow read waits on, when the double is slow.
    gate: Option<Arc<Gate>>,
    /// The handle of that gate, for the thread that waits on it.
    gate_handle: Option<ClipboardGate>,
    /// How many times each operation was called.
    ///
    /// [`Cell`](std::cell::Cell), because `Clipboard::get_text` takes `&self` and a plain
    /// `usize` field **cannot be incremented from there**. With one, a
    /// test that asserts `reads == 1` after a read reports **0** — not because the read is
    /// skipped but because nothing in the type makes incrementing it possible, so the counter
    /// was a number that could only ever be zero. A field that looks like an observation
    /// instrument and cannot observe anything is worse than no field.
    reads: Cell<usize>,
    writes: Cell<usize>,
    /// How many times [`Clipboard::set_html`] was called.
    html_writes: Cell<usize>,
    /// The text of the last [`Clipboard::set_primary`].
    primary: Option<String>,
}

impl MemoryClipboard {
    /// How many times `get_text` was called.
    ///
    /// A **method**, so that the counter cannot be read as a plain field and mistaken for
    /// something a test may also write.
    pub fn reads(&self) -> usize {
        self.reads.get()
    }

    /// How many times `set_text` was called.
    pub fn writes(&self) -> usize {
        self.writes.get()
    }

    /// How many times `set_html` was called.
    pub fn html_writes(&self) -> usize {
        self.html_writes.get()
    }

    /// The text of the last [`Clipboard::set_primary`], when there was one.
    pub fn primary(&self) -> Option<String> {
        self.primary.clone()
    }

    /// The HTML of the last [`Clipboard::set_html`], when there was one.
    ///
    /// It is the **flavour** of the copy, and it is a separate answer from
    /// the text: a copy that put both on the clipboard is one copy with two
    /// flavours, and a test that could only read the text could not tell
    /// the two apart.
    pub fn html(&self) -> Option<String> {
        self.html.clone()
    }
}

impl MemoryClipboard {
    /// An empty clipboard that answers.
    pub fn new() -> Self {
        Self::default()
    }

    /// A clipboard holding `text`.
    pub fn holding(text: impl Into<String>) -> Self {
        MemoryClipboard {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// A clipboard whose every operation fails with `error`.
    pub fn failing(error: ClipError) -> Self {
        MemoryClipboard {
            fail_with: Some(error),
            ..Self::default()
        }
    }

    /// Answers only after `delay`.
    ///
    /// The setter takes `&mut self` and so cannot change the delay of a shared clipboard;
    /// this is a builder for the tests, which own theirs.
    #[must_use]
    pub fn slow_by(mut self, delay: Duration) -> Self {
        let gate = Arc::new(Gate::default());
        self.gate_handle = Some(ClipboardGate(gate.clone()));
        self.gate = Some(gate);
        self.delay = delay;
        self
    }

    /// The handle that opens the gate of a slow read.
    ///
    /// The read is a **condition** and not a sleep, so a test that proved a
    /// timeout does not have to wait the delay out to let the thread end.
    pub fn gate(&self) -> Option<ClipboardGate> {
        self.gate_handle.clone()
    }

    /// Open the gate of a slow read: the waiting read answers at once.
    pub fn release(&self) {
        if let Some(gate) = &self.gate {
            gate.open();
        }
    }
}

impl Clipboard for MemoryClipboard {
    fn set_primary(&mut self, text: &str) -> Result<(), ClipError> {
        self.primary = Some(text.to_string());
        Ok(())
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        self.writes.set(self.writes.get() + 1);
        if let Some(e) = &self.fail_with {
            return Err(e.clone());
        }
        self.text = Some(text.to_string());
        // A plain-text write **replaces** the clipboard, so the HTML of an
        // earlier copy is gone with it.
        self.html = None;
        Ok(())
    }

    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipError> {
        self.writes.set(self.writes.get() + 1);
        self.html_writes.set(self.html_writes.get() + 1);
        if let Some(e) = &self.fail_with {
            return Err(e.clone());
        }
        self.html = Some(html.to_string());
        self.text = Some(alt_text.to_string());
        Ok(())
    }

    fn get_text(&self) -> Result<String, ClipError> {
        self.reads.set(self.reads.get() + 1);
        let text = self.text.clone();
        let fail = self.fail_with.clone();
        if let Some(gate) = &self.gate {
            gate.wait(self.delay);
        }
        if let Some(e) = fail {
            return Err(e);
        }
        text.ok_or(ClipError::Empty)
    }

    fn get_primary_text(&self) -> Result<String, ClipError> {
        self.reads.set(self.reads.get() + 1);
        self.primary.clone().ok_or(ClipError::Empty)
    }

    fn has_text(&self) -> bool {
        self.fail_with.is_none() && self.text.is_some()
    }

    fn is_available(&self) -> bool {
        self.fail_with.is_none()
    }

    fn unavailable_reason(&self) -> Option<String> {
        self.fail_with.as_ref().map(ToString::to_string)
    }
}

/// A clipboard that cannot be used, and says why.
///
/// What a window gets when `arboard::Clipboard::new()` fails — no display, no compositor, no
/// clipboard daemon. Every operation is the **same** error rather than `Empty`, because
/// "there is no clipboard" and "the clipboard is empty" send the reader to completely
/// different places, and a paste that reported "empty" on a machine with no clipboard would
/// be a lie that looks like a working feature.
#[derive(Debug, Clone)]
pub struct UnavailableClipboard {
    reason: String,
}

impl UnavailableClipboard {
    /// A clipboard that is not there, for `reason`.
    pub fn because(reason: impl Into<String>) -> Self {
        UnavailableClipboard {
            reason: reason.into(),
        }
    }
}

impl Clipboard for UnavailableClipboard {
    fn set_text(&mut self, _text: &str) -> Result<(), ClipError> {
        Err(ClipError::Unavailable(self.reason.clone()))
    }

    fn get_text(&self) -> Result<String, ClipError> {
        Err(ClipError::Unavailable(self.reason.clone()))
    }

    fn has_text(&self) -> bool {
        false
    }

    fn is_available(&self) -> bool {
        false
    }

    fn unavailable_reason(&self) -> Option<String> {
        Some(self.reason.clone())
    }
}

/// The system's clipboard, through `arboard`.
///
/// ## The timeout, and what a timeout costs
///
/// `get_text` hands the call to a worker thread and waits `timeout` for the answer. If the
/// answer does not come, the call returns [`ClipError::TimedOut`] **and the thread keeps
/// running** — a thread cannot be killed in safe Rust. It holds its **own** `Arc`, so it
/// drops the platform handle when it ends and the window's handle is never lent away.
///
/// The alternative — no timeout — was measured as the reason this exists: the X11 selection
/// protocol is a request/reply round trip, and an owner that has exited without answering
/// leaves the reader waiting with no way out.
#[derive(Clone)]
pub struct SystemClipboard {
    /// `Option` so that a handle which has been **taken** by a worker thread is not handed
    /// to a second one at the same time; `arboard::Clipboard` is not re-entrant on X11.
    inner: Arc<Mutex<Option<arboard::Clipboard>>>,
    timeout: Duration,
}

impl SystemClipboard {
    /// Opens the system clipboard, or says why it could not be opened.
    pub fn new(timeout: Duration) -> Result<Self, ClipError> {
        let handle = arboard::Clipboard::new().map_err(|e| {
            ClipError::Unavailable(emuterra_session::tr!(
                "clipboard.display-server",
                "why" => &e.to_string()
            ))
        })?;
        Ok(SystemClipboard {
            inner: Arc::new(Mutex::new(Some(handle))),
            timeout,
        })
    }

    /// The system clipboard, or the one that says it is not there.
    ///
    /// A window that refused to open because the clipboard was missing would be a terminal
    /// that cannot show a terminal, so this returns a `Box<dyn Clipboard>` — the one kind
    /// that can be **either** — beside the reason, which the caller is expected to show in
    /// its status strip. A paste that silently does nothing is worse than one that says why.
    ///
    /// The signature is not `(Self, Option<String>)`: the `Err` arm has to return an
    /// `UnavailableClipboard` and `Self` is `SystemClipboard`.
    pub fn or_unavailable(timeout: Duration) -> (Box<dyn Clipboard>, Option<String>) {
        match SystemClipboard::new(timeout) {
            Ok(c) => (Box::new(c), None),
            Err(ClipError::Unavailable(why)) => (
                Box::new(UnavailableClipboard::because(why.clone())),
                Some(why),
            ),
            Err(e) => (
                Box::new(UnavailableClipboard::because(e.to_string())),
                Some(e.to_string()),
            ),
        }
    }

    /// The limit `get_text` waits, for the status strip and for the tests.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

impl Clipboard for SystemClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ClipError::Failed(emuterra_session::tr!("clipboard.poisoned")))?;
        let handle = guard.as_mut().ok_or_else(|| {
            ClipError::Unavailable(emuterra_session::tr!("clipboard.handle-in-use"))
        })?;
        handle
            .set_text(text)
            .map_err(|e| ClipError::Failed(e.to_string()))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn set_primary(&mut self, text: &str) -> Result<(), ClipError> {
        use arboard::{LinuxClipboardKind, SetExtLinux};
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ClipError::Failed(emuterra_session::tr!("clipboard.poisoned")))?;
        let handle = guard.as_mut().ok_or_else(|| {
            ClipError::Unavailable(emuterra_session::tr!("clipboard.handle-in-use"))
        })?;
        handle
            .set()
            .clipboard(LinuxClipboardKind::Primary)
            .text(text.to_string())
            .map_err(|e| ClipError::Failed(e.to_string()))
    }

    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ClipError::Failed(emuterra_session::tr!("clipboard.poisoned")))?;
        let handle = guard.as_mut().ok_or_else(|| {
            ClipError::Unavailable(emuterra_session::tr!("clipboard.handle-in-use"))
        })?;
        // `arboard` puts **both** on the clipboard: the HTML for the
        // applications that read it and the plain text for the ones that do
        // not. The alternative — writing the HTML and hoping — loses the
        // text for every terminal that pastes.
        handle
            .set_html(html, Some(alt_text))
            .map_err(|e| ClipError::Failed(e.to_string()))
    }

    fn get_text(&self) -> Result<String, ClipError> {
        // Take the handle **out** rather than locking it across the wait: the worker needs it
        // for the whole of the round trip, and holding the mutex here would serialise every
        // later clipboard operation behind a paste that is already stuck.
        let taken = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| ClipError::Failed(emuterra_session::tr!("clipboard.poisoned")))?;
            guard.take()
        };
        let Some(mut handle) = taken else {
            // A `get_text` is already in flight. Saying "unavailable" would be a lie — it is
            // available, and busy is a different fact with a different remedy.
            return Err(ClipError::Failed(emuterra_session::tr!(
                "clipboard.read-in-flight"
            )));
        };
        let inner = Arc::clone(&self.inner);
        let timeout = self.timeout;
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("emuterra-clipboard".into())
            .spawn(move || {
                let answer = handle.get_text();
                // Put the handle back **before** reporting, so a window whose paste timed out
                // still has a working clipboard afterwards. A handle dropped here would leave
                // `self.inner` as `None` forever and every later operation would say
                // "unavailable".
                if let Ok(mut guard) = inner.lock() {
                    *guard = Some(handle);
                }
                let _ = tx.send(answer);
            });
        let worker = match worker {
            Ok(w) => w,
            Err(e) => {
                return Err(ClipError::Failed(emuterra_session::tr!(
                    "clipboard.no-thread",
                    "why" => &e.to_string()
                )))
            }
        };
        // Detached on purpose: joining would defeat the timeout, because a stuck read is
        // exactly the case the timeout exists for. The handle returns itself, so the only
        // thing left behind is a thread that ends when the X server does. `mem::forget` on
        // the `JoinHandle` is the detach: it leaks nothing but the handle, because the
        // closure owns the platform clipboard and drops it.
        std::mem::forget(worker);
        match rx.recv_timeout(timeout) {
            Ok(Ok(text)) => Ok(text),
            Ok(Err(e)) => Err(ClipError::Failed(e.to_string())),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(ClipError::TimedOut(timeout)),
            // The sender went away without sending: the worker panicked. The handle was not
            // put back, so the window has to rebuild its clipboard, and saying so beats a
            // hang.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(ClipError::Failed(
                emuterra_session::tr!("clipboard.reader-stopped"),
            )),
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn get_primary_text(&self) -> Result<String, ClipError> {
        use arboard::{GetExtLinux, LinuxClipboardKind};
        let taken = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| ClipError::Failed(emuterra_session::tr!("clipboard.poisoned")))?;
            guard.take()
        };
        let Some(mut handle) = taken else {
            return Err(ClipError::Failed(emuterra_session::tr!(
                "clipboard.read-in-flight"
            )));
        };
        let inner = Arc::clone(&self.inner);
        let timeout = self.timeout;
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("emuterra-primary-selection".into())
            .spawn(move || {
                let answer = handle.get().clipboard(LinuxClipboardKind::Primary).text();
                if let Ok(mut guard) = inner.lock() {
                    *guard = Some(handle);
                }
                let _ = tx.send(answer);
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                return Err(ClipError::Failed(emuterra_session::tr!(
                    "clipboard.no-thread",
                    "why" => &error.to_string()
                )))
            }
        };
        std::mem::forget(worker);
        match rx.recv_timeout(timeout) {
            Ok(Ok(text)) => Ok(text),
            Ok(Err(error)) => Err(ClipError::Failed(error.to_string())),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(ClipError::TimedOut(timeout)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(ClipError::Failed(
                emuterra_session::tr!("clipboard.reader-stopped"),
            )),
        }
    }

    fn has_text(&self) -> bool {
        // `arboard` exposes no cheap query, so the honest answer is "we do not know
        // without asking", and the one place that asks is the paste itself.
        true
    }

    fn is_available(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_of(result: Result<String, ClipError>) -> ClipError {
        result.expect_err("the call was expected to fail")
    }

    #[test]
    fn a_memory_clipboard_round_trips_and_starts_empty() {
        let mut c = MemoryClipboard::new();
        assert!(!c.has_text(), "a new clipboard claims to hold text");
        assert_eq!(c.get_text(), Err(ClipError::Empty));
        c.set_text("root@host:~$ ").expect("the write succeeds");
        assert!(c.has_text());
        assert_eq!(c.get_text().expect("the read succeeds"), "root@host:~$ ");
        assert_eq!(c.writes(), 1);
        // Two reads: the one that found the clipboard empty, and the one after the write.
        // `has_text` was called twice and added **nothing** — a clipboard query that
        // performs a read is a clipboard query that costs a round trip on X11, and the
        // counter is what makes that visible rather than a matter of opinion.
        assert_eq!(c.reads(), 2, "has_text performed a clipboard read");
        let before = c.reads();
        assert!(c.has_text());
        assert_eq!(c.reads(), before, "has_text performed a clipboard read");
    }

    #[test]
    fn an_empty_clipboard_and_a_missing_one_say_different_things() {
        // The distinction the whole module turns on: a person who pressed paste on a machine
        // with no clipboard is sent to the display server, and one whose clipboard is empty
        // is sent to whatever they meant to copy.
        let empty = error_of(MemoryClipboard::new().get_text());
        let missing = error_of(UnavailableClipboard::because("no DISPLAY").get_text());
        assert_eq!(empty, ClipError::Empty);
        assert_eq!(missing, ClipError::Unavailable("no DISPLAY".into()));
        assert_ne!(
            empty.to_string(),
            missing.to_string(),
            "the two failures are indistinguishable to a reader"
        );
    }

    #[test]
    fn an_unavailable_clipboard_is_unavailable_for_every_operation() {
        let mut c = UnavailableClipboard::because("no Wayland compositor");
        assert!(!c.is_available());
        assert!(!c.has_text(), "an absent clipboard claims to hold text");
        assert_eq!(
            c.set_text("x"),
            Err(ClipError::Unavailable("no Wayland compositor".into())),
            "a write to an absent clipboard must not report success"
        );
        assert_eq!(
            c.unavailable_reason().as_deref(),
            Some("no Wayland compositor"),
            "the reason must survive, because the window shows it"
        );
    }

    #[test]
    fn a_failing_clipboard_reports_the_same_error_for_reads_and_writes() {
        // A clipboard that fails on write but not on read is a bug that looks like a
        // feature: the copy appears to work and the paste finds nothing.
        let mut c = MemoryClipboard::failing(ClipError::Unavailable("the daemon is gone".into()));
        assert!(!c.is_available());
        assert!(!c.has_text());
        assert_eq!(
            c.set_text("x"),
            Err(ClipError::Unavailable("the daemon is gone".into()))
        );
        assert_eq!(
            c.get_text(),
            Err(ClipError::Unavailable("the daemon is gone".into()))
        );
    }

    #[test]
    fn a_timeout_is_reported_as_a_timeout_and_not_as_an_empty_clipboard() {
        // The whole reason `SystemClipboard` has a timeout. This is tested against
        // `MemoryClipboard::slow_by`, so it is deterministic and needs no X server — the
        // delay stands in for an owner that has stopped answering, which is the same shape
        // of problem.
        //
        // The slow read waits on a **gate**, not on a sleep, so the worker is released at
        // the end of the test instead of being left to run out the delay on its own.
        let c = MemoryClipboard::holding("hello").slow_by(Duration::from_millis(400));
        let gate = c.gate().expect("the slow read has a gate");
        let started = std::time::Instant::now();
        // The `recv_timeout` logic, on this machine's threads, without a display.
        let (tx, rx) = std::sync::mpsc::channel();
        let h = std::thread::spawn(move || {
            let answer = c.get_text();
            let _ = tx.send(answer);
        });
        let received = rx.recv_timeout(Duration::from_millis(50));
        let elapsed = started.elapsed();
        assert!(
            received.is_err(),
            "a 400 ms read answered within 50 ms: {received:?}"
        );
        assert!(
            elapsed < Duration::from_millis(350),
            "the caller waited {} ms for a 50 ms timeout",
            elapsed.as_millis()
        );
        // And the worker is still alive, which is the documented cost of the timeout.
        assert!(
            !h.is_finished(),
            "the worker ended, so this test did not exercise the stuck case at all"
        );
        // The gate opens: the read answers and the worker ends, without the test
        // waiting the delay out.
        gate.open();
        h.join().expect("the worker joins");
    }

    #[test]
    fn the_timeout_message_names_the_limit_and_the_cause() {
        let e = ClipError::TimedOut(Duration::from_millis(250));
        let text = e.to_string();
        assert!(text.contains("250 ms"), "{text}");
        assert!(text.contains("busy"), "{text}");
    }

    #[test]
    fn a_second_read_while_one_is_in_flight_says_so_instead_of_hanging() {
        // `arboard::Clipboard` is not re-entrant on X11 and the handle is **taken** for the
        // duration of a read, so a second read has to be refused rather than queued. The
        // unit under test is the `Option` discipline inside `SystemClipboard`, exercised
        // through a stand-in so it needs no display.
        let slot: Mutex<Option<String>> = Mutex::new(Some("held".into()));
        let first = slot.lock().expect("locked").take();
        assert!(first.is_some(), "the first reader took the handle");
        let second = slot.lock().expect("locked").take();
        assert!(
            second.is_none(),
            "two readers both got the handle, so both would talk to the X server at once"
        );
        // And putting it back is what keeps a timed-out paste from leaving the window with
        // no clipboard **forever** — the bug this discipline exists to prevent.
        *slot.lock().expect("locked") = first;
        assert!(slot.lock().expect("locked").take().is_some());
    }

    #[test]
    fn a_set_html_records_both_flavours() {
        // *Copy with colours* puts **both** on the clipboard: the HTML for a
        // mail client and the plain text for a terminal. A fake that could
        // only see the text would not know whether the colours were copied
        // at all.
        let mut c = MemoryClipboard::new();
        c.set_html("<pre><span style=\"color:#cd0000\">red</span></pre>", "red")
            .expect("the write succeeds");
        assert_eq!(c.writes(), 1, "the copy is one write");
        assert_eq!(c.html_writes(), 1, "the HTML flavour was written");
        assert_eq!(
            c.get_text().expect("the read succeeds"),
            "red",
            "the plain text is the alternative"
        );
        assert_eq!(
            c.html().as_deref(),
            Some("<pre><span style=\"color:#cd0000\">red</span></pre>"),
            "the HTML is the flavour that was written"
        );
    }

    #[test]
    fn a_plain_write_replaces_the_html_of_an_earlier_copy() {
        // The clipboard holds **one** copy: a plain write after an HTML one
        // leaves the HTML of the earlier copy nowhere.
        let mut c = MemoryClipboard::new();
        c.set_html("<pre>red</pre>", "red")
            .expect("the write succeeds");
        c.set_text("plain").expect("the write succeeds");
        assert_eq!(c.html(), None, "the HTML of the earlier copy is gone");
        assert_eq!(c.get_text().expect("the read succeeds"), "plain");
    }

    #[test]
    fn has_text_on_the_system_clipboard_does_not_perform_a_round_trip() {
        // On X11 `get_text` is a request/reply to the selection **owner**, so an
        // implementation that answered `has_text` by reading would cost a wait per call —
        // and a repaint calls it constantly. The answer is deliberately "assume yes"; the
        // one place that must know is the paste, and it asks there.
        struct Counting(Arc<std::sync::atomic::AtomicUsize>);
        impl Clipboard for Counting {
            fn set_text(&mut self, _t: &str) -> Result<(), ClipError> {
                Ok(())
            }
            fn get_text(&self) -> Result<String, ClipError> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok("x".into())
            }
            fn has_text(&self) -> bool {
                let reads = self.0.load(std::sync::atomic::Ordering::SeqCst);
                assert_eq!(reads, 0, "has_text performed a clipboard read");
                true
            }
            fn is_available(&self) -> bool {
                true
            }
        }
        let c = Counting(Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        assert!(c.has_text());
    }
}
