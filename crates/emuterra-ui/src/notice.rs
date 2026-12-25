//! The **notice** — a fact with a lifetime.
//!
//! ## What this is
//!
//! A **transient fact**: a transfer finished, a key was saved, a host key was
//! pinned. It is not a **question** — the program does not wait for an answer —
//! and it is not a **page** — it is not a place a person goes to. It
//! **arrives**, is **seen**, and **goes away**.
//!
//! ## Why it is not a modal
//!
//! A modal hides the terminal, takes the keyboard and waits. A fact does none
//! of those: the terminal behind it is still running, the keys still go to the
//! shell, and the fact is gone in a few seconds. A fact kept in a modal is a
//! modal by another name — the one thing the whole redesign is about.
//!
//! ## The lifetime is **one** value, in **one** place
//!
//! [`DEFAULT_TTL`] is the only lifetime in the program. A second value would
//! be a second answer to "how long does a fact stay on screen", and the two
//! would drift the first time somebody wanted a longer one.
//!
//! ## The clock is the **window's own**
//!
//! A notice's age is measured on [`crate::host_details_dialog::Clock`] — the
//! monotonic clock the window already measures the password's reveal and the
//! clipboard's clearing on. **One** clock in the window, and the test
//! **steps** it instead of sleeping: a test that waits for a notice to end is
//! a test that is slow and flaky on a loaded machine.
//!
//! ## What the module does **not** do
//!
//! It does not draw the notice and it does not decide when a fact is worth
//! raising: it holds the facts, their lifetimes and their dismissals, and
//! the window decides which facts to raise and the chrome draws them.

use std::time::Duration;

/// How long a notice lives.
///
/// **One** value, in **one** place: the answer to "how long does a fact stay
/// on screen" is a single number in the program, and a second one would be a
/// second answer.
pub const DEFAULT_TTL: Duration = Duration::from_secs(6);

/// How many notices are live at once.
///
/// The stack is **bounded**, because a window that raises facts faster than
/// they end would cover its own bottom-right corner with notices. The oldest
/// goes when the bound is reached: the newest fact is the one a person is
/// reading.
pub const MAX_LIVE: usize = 3;

/// What kind of fact a notice carries.
///
/// The kinds are the **facts the window raises**, and each one is a thing
/// that happened rather than a thing that is asked: the answer to a question
/// is a modal, and a fact is a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    /// A **transfer finished**.
    TransferFinished,
    /// A **key was saved**.
    KeySaved,
    /// A **host key was pinned**.
    HostKeyPinned,
    /// Something was **copied** to the clipboard.
    Copied,
    /// An **update** was found.
    Update,
    /// A reversible deletion with Undo still available.
    UndoDelete,
    /// Any other fact the window raises.
    Fact,
}

impl NoticeKind {
    /// The kind's own name — for the status strip's cell and for a log line.
    pub fn name(self) -> &'static str {
        match self {
            NoticeKind::TransferFinished => "transfer-finished",
            NoticeKind::KeySaved => "key-saved",
            NoticeKind::HostKeyPinned => "host-key-pinned",
            NoticeKind::Copied => "copied",
            NoticeKind::Update => "update",
            NoticeKind::UndoDelete => "undo-delete",
            NoticeKind::Fact => "fact",
        }
    }
}

/// A fact with a lifetime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// What kind of fact this is.
    pub kind: NoticeKind,
    /// The sentence the notice shows.
    pub text: String,
    /// When it was born — **milliseconds on the window's own clock**.
    ///
    /// A number and not an [`std::time::Instant`], because the window's clock
    /// is the one the rest of the program measures time on, and a second
    /// timeline would be a second answer to "how long has this been true".
    pub born: u64,
    /// How long it lives.
    pub ttl: Duration,
}

impl Notice {
    /// A notice of `kind`, born at `born`, living for [`DEFAULT_TTL`].
    pub fn new(kind: NoticeKind, text: impl Into<String>, born: u64) -> Self {
        Self {
            kind,
            text: text.into(),
            born,
            ttl: DEFAULT_TTL,
        }
    }

    /// A notice of `kind` that lives for `ttl`.
    pub fn with_ttl(kind: NoticeKind, text: impl Into<String>, born: u64, ttl: Duration) -> Self {
        Self {
            kind,
            text: text.into(),
            born,
            ttl,
        }
    }

    /// Whether the notice has outlived its lifetime at `now`.
    ///
    /// The age is measured in **milliseconds**, and the lifetime is rounded
    /// **up** to the next millisecond: a lifetime of less than a millisecond
    /// would otherwise be a notice that is born already expired.
    pub fn is_expired(&self, now: u64) -> bool {
        let ttl_ms = self.ttl.as_millis().max(1) as u64;
        now.saturating_sub(self.born) >= ttl_ms
    }

    /// How long the notice has been alive at `now`, in milliseconds.
    pub fn age_ms(&self, now: u64) -> u64 {
        now.saturating_sub(self.born)
    }
}

/// The stack of the live notices.
///
/// The **newest is on top**: a fact that just happened is the one a person is
/// reading, and the stack is read from the top down.
#[derive(Debug, Clone, Default)]
pub struct NoticeStack {
    notices: Vec<Notice>,
}

impl NoticeStack {
    /// The empty stack.
    pub fn new() -> Self {
        Self::default()
    }

    /// The live notices, **newest first**.
    pub fn live(&self) -> &[Notice] {
        &self.notices
    }

    /// How many notices are live.
    pub fn len(&self) -> usize {
        self.notices.len()
    }

    /// Whether there is no notice at all.
    pub fn is_empty(&self) -> bool {
        self.notices.is_empty()
    }

    /// The notice at `index`, counted from the top.
    pub fn get(&self, index: usize) -> Option<&Notice> {
        self.notices.get(index)
    }

    /// Puts a notice on the top of the stack.
    ///
    /// The stack is **bounded**: when it is full the **oldest** goes, because
    /// the newest fact is the one a person is reading and the oldest is the
    /// one they have already read.
    pub fn push(&mut self, notice: Notice) {
        self.notices.insert(0, notice);
        self.notices.truncate(MAX_LIVE);
    }

    /// Removes the notices that have outlived their lifetime, and says how
    /// many went.
    ///
    /// The caller supplies `now`, because the caller owns the clock: a stack
    /// that read the clock itself would be a second clock, and a test could
    /// not move time.
    pub fn expire(&mut self, now: u64) -> usize {
        let before = self.notices.len();
        self.notices.retain(|notice| !notice.is_expired(now));
        before - self.notices.len()
    }

    /// Removes the notice at `index`, counted from the top, and says whether
    /// there was one.
    ///
    /// The **person's** own way out: a notice that could not be dismissed
    /// would be a thing on the screen that a person cannot get rid of.
    pub fn dismiss(&mut self, index: usize) -> bool {
        if index >= self.notices.len() {
            return false;
        }
        self.notices.remove(index);
        true
    }

    /// Removes every notice of one kind, preserving the other facts' order.
    pub fn dismiss_kind(&mut self, kind: NoticeKind) -> usize {
        let before = self.notices.len();
        self.notices.retain(|notice| notice.kind != kind);
        before - self.notices.len()
    }
}

/// What a key did to the notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKey {
    /// The key is **not** the notice's — it reaches the shell behind it.
    Pass,
    /// The notice is **dismissed**.
    Dismiss,
}

/// What the key means to the notice, given whether a notice is **up**.
///
/// ## The rule
///
/// A notice does **not** take the keyboard: every key a person types while a
/// notice is up reaches the shell behind it. The **one** exception is the
/// notice's own **dismissal key** — `Esc`, the key a person presses to make
/// a thing go away — and it is taken **only** while a notice is on the
/// screen.
///
/// A notice that took the keyboard on its own would be a modal with a
/// lifetime; a notice that took **no** key would have no keyboard path at
/// all, and a target only a mouse can reach is a target a keyboard-only
/// person cannot use.
///
/// ## What the shell loses, and for how long
///
/// `Esc` — and only `Esc` — and only while a notice is on the screen: the
/// notice lives six seconds, and after that the key is the shell's again.
/// The **cost** is named here on purpose: a person who presses `Esc` to
/// clear a line in the shell clears the **notice** first, and the shell sees
/// the second `Esc`. It is the price of a fact that can be made to go away
/// without a mouse.
pub fn notice_key(up: bool, key: &emuterra_termcore::Key) -> NoticeKey {
    use emuterra_termcore::KeyCode;
    if !up {
        // No notice is on the screen: every key is the shell's.
        return NoticeKey::Pass;
    }
    match key.code {
        KeyCode::Escape => NoticeKey::Dismiss,
        _ => NoticeKey::Pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_is_born_and_ends_by_itself() {
        let notice = Notice::new(NoticeKind::Copied, "copied", 1_000);
        assert!(!notice.is_expired(1_000), "it is new");
        assert!(!notice.is_expired(1_000 + DEFAULT_TTL.as_millis() as u64 - 1));
        assert!(
            notice.is_expired(1_000 + DEFAULT_TTL.as_millis() as u64),
            "and it ends when its lifetime is up"
        );
    }

    #[test]
    fn the_newest_notice_is_on_top() {
        let mut stack = NoticeStack::new();
        stack.push(Notice::new(NoticeKind::KeySaved, "first", 0));
        stack.push(Notice::new(NoticeKind::Copied, "second", 0));
        assert_eq!(stack.live()[0].text, "second");
        assert_eq!(stack.live()[1].text, "first");
    }

    #[test]
    fn a_dismissed_notice_is_gone_at_once() {
        let mut stack = NoticeStack::new();
        stack.push(Notice::new(NoticeKind::Copied, "one", 0));
        assert!(stack.dismiss(0));
        assert!(stack.is_empty());
        assert!(!stack.dismiss(0), "and there is nothing to dismiss");
    }

    #[test]
    fn the_dismissal_key_is_the_only_one_the_notice_takes() {
        use emuterra_termcore::Key;
        use emuterra_termcore::KeyCode;
        let escape = Key {
            code: KeyCode::Escape,
            shift: false,
            ctrl: false,
            alt: false,
        };
        let letter = Key {
            code: KeyCode::Char('l'),
            shift: false,
            ctrl: false,
            alt: false,
        };
        // **No notice is up**: every key is the shell's.
        assert_eq!(notice_key(false, &escape), NoticeKey::Pass);
        assert_eq!(notice_key(false, &letter), NoticeKey::Pass);
        // **A notice is up**: the dismissal key is the only one it takes.
        assert_eq!(notice_key(true, &escape), NoticeKey::Dismiss);
        assert_eq!(
            notice_key(true, &letter),
            NoticeKey::Pass,
            "a letter still reaches the shell"
        );
    }

    #[test]
    fn the_stack_is_bounded() {
        let mut stack = NoticeStack::new();
        for i in 0..(MAX_LIVE + 2) {
            stack.push(Notice::new(NoticeKind::Fact, format!("{i}"), 0));
        }
        assert_eq!(stack.len(), MAX_LIVE);
        assert_eq!(stack.live()[0].text, format!("{}", MAX_LIVE + 1));
    }
}
