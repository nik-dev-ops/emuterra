//! What a **tab** is, and the arithmetic between a tab index and a session.
//!
//! ## Why this file exists
//!
//! Before the Home tab a tab index and a pane index were the same number, so
//! `self.panes[self.active]` meant both. The Home tab owns **no session**, and the
//! moment it exists the two numbers part company: with one session open, tab 0 is Home
//! and tab 1 is the first session.
//!
//! That is not a detail. Every `self.panes[self.active]` in the window becomes a
//! **different session's** grid the day Home is tab 0, and nothing about the change
//! looks wrong — the window draws, the keys are typed, and they arrive somewhere the
//! person cannot see. So the tab list is asked what a tab *is*
//! ([`tab_at`]), and a session is only ever reached through that answer.
//!
//! ## A tab is a **tree** of panes
//!
//! So the number this module counts is the number of **tabs**, not the number of
//! panes, and a tab's own panes are the tree's business, not this file's.
//!
//! ## Four functions and no state
//!
//! `home` and `tabs` are the window's facts; everything here is derived from them.
//! Nothing in this module holds a value, so a stale answer is impossible — the kind
//! of defect a struct with a cached `Vec<TabKind>` would bring back on the day a tab
//! is closed.
//!
//! ## The one exception: the **identities**
//!
//! [`TabIds`] hands out the numbers the IPC names a tab by. It is an allocator and not
//! a fact about the window: it holds no answer, and the window's own facts are still
//! derived from the panes and the tabs.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// The allocator of the **tabs' identities**.
///
/// ## Why the tabs need identities at all
///
/// Because the IPC names a tab by one: the `ListTabs` answer carries it and the
/// `CloseTab` request carries it. An index would not do — the indices are
/// renumbered every time a tab in front of them is closed, so the id a client
/// was given would name another tab by the time it used it.
///
/// ## Why the counter is the **process's**
///
/// Because a tab can leave one window and arrive in another, and two windows
/// with a counter each would hand out the same number twice — which is exactly
/// the defect the **pane** identities already had (see
/// [`crate::pane_tree::PaneIds`]).
#[derive(Debug, Clone)]
pub struct TabIds {
    next: Arc<AtomicU64>,
}

/// The process's counter — the one every window's allocator is.
fn process_counter() -> Arc<AtomicU64> {
    static COUNTER: OnceLock<Arc<AtomicU64>> = OnceLock::new();
    COUNTER.get_or_init(|| Arc::new(AtomicU64::new(0))).clone()
}

impl Default for TabIds {
    fn default() -> Self {
        Self::new()
    }
}

impl TabIds {
    /// The **process's** allocator — the same counter every window uses.
    pub fn new() -> Self {
        TabIds {
            next: process_counter(),
        }
    }

    /// The next identity, never one that was handed out before.
    pub fn allocate(&mut self) -> u64 {
        self.next.fetch_add(1, Ordering::SeqCst)
    }

    /// How many identities have been handed out.
    pub fn issued(&self) -> u64 {
        self.next.load(Ordering::SeqCst)
    }
}

/// One tab of the tab strip: the pinned Home tab, or a session's tab.
///
/// `usize` is an index into the window's **session tabs**, not a pane index — that is
/// the whole point of the enum. A `TabKind::Session(0)` is the first session tab
/// whatever Home is and however many panes that tab holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    /// The pinned Home tab. It owns **no** session, so there is no pane behind it.
    Home,
    /// The tab of the session tab `usize` — a tab that holds a **tree** of
    /// panes.
    Session(usize),
    /// The **Files tab**: the local pane, the remote pane and the transfer
    /// queue.
    ///
    /// ## Why it is a kind and not a pane
    ///
    /// Because it owns **no session** — it is the window's own browser, and the
    /// browser is over **both** sides (this machine and the server), not over
    /// one of them. So it has no pane behind it, exactly like Home, and its
    /// index in the strip is **never** a pane's index.
    ///
    /// The kind is here so the window can **name** what it opened — a panel
    /// that opens the Files tab says so with a [`TabKind`] and not with a
    /// string.
    ///
    /// ## It is **in** the strip
    ///
    /// It was a kind that named a thing the window opened and then drew as a
    /// **floating sheet** over the terminal. It is a **page** now: a tab in the
    /// strip, drawn in the band, with the terminal behind it still running.
    /// So the tab arithmetic **does** count it — as a **flag** of its own, so
    /// that opening it moves no session tab
    /// and so that its index can never be read as a pane's.
    Files,
    /// The **Settings page**: the one page a window holds, at the strip's
    /// **end**.
    ///
    /// ## Why it is a kind and not a modal sheet
    ///
    /// Because a sheet is a keyboard trap and a shell that stops: a page that is
    /// a **tab** leaves the terminal behind it running and leaves every key the
    /// page does not want on its way to the shell.
    ///
    /// ## Why it is **last**
    ///
    /// Because opening it must not move the person's session tabs: [`tab_at`]
    /// keeps `Session(i)` where it was, [`tab_of_session`] does not even take
    /// the page into account, and a window that opened the page and shifted its
    /// own tabs by one would be a strip where the tab under the pointer is not
    /// the tab that was clicked.
    Settings,
    /// The **Help page**: the key bindings, and a **search** over them.
    ///
    /// The third page that owns **no session**, and the same reason as the
    /// other two: a page is the window's own content, drawn in the band, and
    /// the terminal behind it keeps running.
    Help,
    /// The **Diagnostics page**: the SSH config's findings.
    ///
    /// The fourth page that owns **no session**, and the same reason as the
    /// other three.
    Diagnostics,
    /// The **Commands page**: the pane's command history.
    ///
    /// The fifth page that owns **no session**, and the same reason as the
    /// other four.
    Commands,
    /// The **form page**: the ten purposes that are not questions and became
    /// pages.
    ///
    /// The sixth page that owns **no session**, and the same reason as the
    /// other five: a page is the window's own content, drawn in the band, and
    /// the terminal behind it keeps running.
    ///
    /// It is **one** kind for the ten, and not ten kinds, because the ten are
    /// one **shape**: a form drawn in the band. The tab's
    /// **title** says which form it is.
    Form,
    /// The **Hosts page**: every configured host and every bookmark.
    ///
    /// A page that owns **no session**, and the same reason as the other
    /// pages: a page is the window's own content, drawn in the band, and the
    /// terminal behind it keeps running.
    Hosts,
    /// The **Keybindings page**: the table of rebindable actions.
    ///
    /// A page that owns **no session**, and the same reason as the other
    /// pages.
    Keybindings,
}

impl TabKind {
    /// The **session tab** this kind names, and `None` for Home and for the Files
    /// tab.
    ///
    /// `Option` rather than a `usize` sentinel because "Home shows no session" is a
    /// fact and `usize::MAX` would be a number a caller could pass on by accident.
    pub fn session(self) -> Option<usize> {
        match self {
            TabKind::Home
            | TabKind::Files
            | TabKind::Settings
            | TabKind::Help
            | TabKind::Diagnostics
            | TabKind::Commands
            | TabKind::Form
            | TabKind::Hosts
            | TabKind::Keybindings => None,
            TabKind::Session(s) => Some(s),
        }
    }
}

/// The **pages** a window holds as tabs in the strip.
///
/// ## One value and not five booleans
///
/// The strip's arithmetic reads every page at once — the count, the order and
/// the index — and five `bool` parameters is a call site where two of them can
/// be swapped without the compiler's help. The pages are one **kind** of tab
/// (they own no session), so they are one value.
///
/// ## A flag is the page's **presence**
///
/// Whether the page is a tab **right now** (extended by
/// the Files page) — and not the page's model, which lives with the window whether
/// the tab is in the strip or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pages {
    /// The **Settings page**.
    pub settings: bool,
    /// The **Files page**.
    pub files: bool,
    /// The **Help page**.
    pub help: bool,
    /// The **Diagnostics page**.
    pub diagnostics: bool,
    /// The **Commands page**.
    pub commands: bool,
    /// The **form page**.
    ///
    /// The ten purposes that are not questions became pages, and they are
    /// **one** page in the strip: a form drawn in the band.
    pub form: bool,
    /// The **Hosts page** — the host manager as a page.
    pub hosts: bool,
    /// The **Keybindings page** — the keybindings table as a page.
    pub keybindings: bool,
}

impl Pages {
    /// How many of the pages are in the strip.
    pub fn count(self) -> usize {
        usize::from(self.settings)
            + usize::from(self.files)
            + usize::from(self.help)
            + usize::from(self.diagnostics)
            + usize::from(self.commands)
            + usize::from(self.form)
            + usize::from(self.hosts)
            + usize::from(self.keybindings)
    }

    /// The pages in the strip's **order**, and their kinds.
    ///
    /// The order is the strip's: the Settings page, then the Files page, then
    /// the Help page. The pages
    /// are last so that opening one moves no session tab.
    pub fn kinds(self) -> Vec<TabKind> {
        let mut kinds = Vec::new();
        if self.settings {
            kinds.push(TabKind::Settings);
        }
        if self.files {
            kinds.push(TabKind::Files);
        }
        if self.help {
            kinds.push(TabKind::Help);
        }
        if self.diagnostics {
            kinds.push(TabKind::Diagnostics);
        }
        if self.commands {
            kinds.push(TabKind::Commands);
        }
        if self.form {
            kinds.push(TabKind::Form);
        }
        if self.hosts {
            kinds.push(TabKind::Hosts);
        }
        if self.keybindings {
            kinds.push(TabKind::Keybindings);
        }
        kinds
    }
}

/// How many tabs the strip shows: one per session tab, plus Home when it is on,
/// plus every **page** the window holds open.
pub fn tab_count(home: bool, tabs: usize, pages: Pages) -> usize {
    tabs + usize::from(home) + pages.count()
}

/// The tab strip's order: Home first when it is enabled, then one per session tab,
/// then the **Settings page**, then the **Files page**.
///
/// The order the painter draws them in and the order [`tab_at`] answers in, which is
/// the point of having both: a strip that draws tabs in one order and hit-tests them
/// in another is a window where the tab you clicked is not the tab you see.
///
/// The pages are last (the Files page among them,
/// too) so opening one does not shift a single session tab, and a person who
/// opens it while looking at `web-1` still has `web-1` where it was when they close
/// it again.
pub fn tab_list(home: bool, tabs: usize, pages: Pages) -> Vec<TabKind> {
    (0..tab_count(home, tabs, pages))
        .filter_map(|i| tab_at(home, tabs, pages, i))
        .collect()
}

/// What tab `i` is, or `None` when there is no such tab.
///
/// ## The one line this whole task turns on
///
/// `Session(i - 1)` with Home on. Written as the arithmetic it is, so the difference
/// between "tab 1 is the first session" and "tab 1 is the second session" is visible
/// in the source rather than in a bug report — and `tests/panes.rs::a_tab_index_is_
/// never_used_as_a_pane_index` fails the moment it is wrong.
///
/// The pages' presence cannot change that line: they are **after** the sessions,
/// so the sessions keep their indices and only [`tab_count`] grows. The Files
/// page is **after** the Settings page, so opening one does
/// not move the other.
pub fn tab_at(home: bool, tabs: usize, pages: Pages, i: usize) -> Option<TabKind> {
    let offset = usize::from(home);
    if home && i == 0 {
        return Some(TabKind::Home);
    }
    if i >= offset && i - offset < tabs {
        return Some(TabKind::Session(i - offset));
    }
    // The pages, in the strip's order — and **after** the sessions, so that
    // opening one moves no session tab.
    for (index, kind) in (offset + tabs..).zip(pages.kinds()) {
        if i == index {
            return Some(kind);
        }
    }
    None
}

/// The tab index of the **session tab** `s`.
///
/// One line, and the reason [`tab_at`] has to exist: adding Home shifts every session
/// tab up by one, so the conversion cannot live at one end only.
pub fn tab_of_session(home: bool, s: usize) -> usize {
    s + usize::from(home)
}

/// After closing the tab `closed` while tab `active` was active: which tab is active
/// now.
///
/// ## The rule, and where it comes from
///
/// **The tab that took the closed tab's place**, which is the existing rule of
/// `close_pane` applied in tab space: closing tab 1 of 4 shows what was in tab 2,
/// because that is the content that used to sit to the right of the cross.
///
/// ## The floor
///
/// Never below `0`, and with Home on never below Home — so closing the **last** session
/// leaves Home showing rather than an index that names no tab at all. That is what
/// stops the window being thrown away for closing a tab.
///
/// The result is clamped to the tabs that exist **after** the close, so a window with
/// no session tabs left answers with Home's own index rather than the first session
/// tab that no longer exists.
///
/// ## The page's own tab
///
/// When the tab that was **active** is the Settings page, the page has been closed
/// and the tab that took its place is the one **before** it: the last session tab, or
/// Home when there is no session. The sessions do not move — closing the page is not a
/// session close, and the page was last precisely so that it could not.
///
/// A session close while the page is open never answers the page's index either: the
/// clamp is over the tabs that are still **sessions**, so a window that closed its last
/// session shows Home (with Home on) and not a page with nothing behind it.
///
/// ## The **Files page's** tab
///
/// The same rule, with the Files page **after** the Settings page:
///
/// * closing the **Settings** page's tab leaves the Files page's tab **in its
///   place** — the Files tab moves down into the gap, and it is the tab that
///   shows;
/// * closing the **Files** page's tab leaves the tab **before** it showing: the
///   Settings page's tab when it is open, and the last session tab when it is
///   not. Either way it is the tab **before** — so the rule stays one rule.
///
/// ## The **Help page's** tab
///
/// The same rule again, and now it is **one** rule for every page: the pages
/// are last, so the page that follows the closed one slides into its place,
/// and a page with nothing after it leaves the tab **before** it showing.
pub fn active_after_close(
    home: bool,
    tabs_before: usize,
    pages: Pages,
    active: usize,
    closed: usize,
) -> usize {
    let Some(kind) = tab_at(home, tabs_before, pages, active) else {
        // An index that names no tab at all answers `0`: Home is the floor, and with
        // Home off `0` is the only tab there is.
        return 0;
    };
    match kind {
        TabKind::Settings
        | TabKind::Files
        | TabKind::Help
        | TabKind::Diagnostics
        | TabKind::Commands
        | TabKind::Form
        | TabKind::Hosts
        | TabKind::Keybindings => {
            // The tab that took the **page's** place: the next page's tab when
            // there is one (it is right after this one and slides down into the
            // gap), and the tab **before** it otherwise — the last session tab,
            // or Home.
            //
            // The rule is one rule for every page: the pages are **last**, so the page that follows
            // slides into the closed one's place, and a page with nothing after
            // it leaves the tab before it showing.
            let kinds = pages.kinds();
            let position = kinds.iter().position(|other| *other == kind).unwrap_or(0);
            return if position + 1 < kinds.len() {
                // The next page's tab — and its index is the closed page's own,
                // because it slides down into the gap.
                active
            } else {
                active.saturating_sub(1)
            };
        }
        TabKind::Home => {
            // Home is pinned and never closes; `0` is its own index.
            return 0;
        }
        TabKind::Session(_) => {}
    }
    let TabKind::Session(s) = kind else {
        // The pages and Home are answered above; this is the session's own
        // arithmetic.
        return 0;
    };
    let left = tabs_before.saturating_sub(1);
    let after = if s > closed {
        s - 1
    } else if s >= left {
        left.saturating_sub(1)
    } else {
        s
    };
    // The tabs that exist after a **session** closed, without the pages: a page
    // is not a session and a session close must not leave it showing.
    tab_of_session(home, after).min(tab_count(home, left, Pages::default()).saturating_sub(1))
}

/// A local tab's **friendly name** when its shell title is a path: the **shell and the last folder** — `pwsh — emuterra`.
///
/// A Windows console titles itself by its executable or its directory
/// (`C:\WINDOWS\system32\cmd.exe`, `Administrator: C:\Users\user\emuterra`), and a
/// strip of those is a strip of truncated paths nobody can tell apart. The
/// shell is the program the pane runs (or the executable the title names), the
/// folder is the working directory the shell reports (`OSC 7`) or the last
/// folder of the title's path. A title that is a **meaningful name**
/// (`build log`) is not a path and is kept as it is — the answer is `None`.
pub fn local_tab_name(
    program: Option<&str>,
    shell_title: &str,
    cwd: Option<&str>,
) -> Option<String> {
    let path = title_path(shell_title)?;
    let shell = program.and_then(program_stem).or_else(|| exe_stem(path));
    let folder = cwd.and_then(last_component).or_else(|| path_folder(path));
    match (shell, folder) {
        (Some(s), Some(f)) => Some(format!("{s} — {f}")),
        (Some(s), None) => Some(s),
        (None, Some(f)) => Some(f),
        (None, None) => None,
    }
}

/// The **full path** a local tab's tooltip says: the
/// working directory the shell reports, or the path in its title. `None` when
/// the title is a meaningful name and no directory is reported — there is no
/// path to say.
pub fn local_tab_path(shell_title: &str, cwd: Option<&str>) -> Option<String> {
    if let Some(c) = cwd.filter(|c| !c.is_empty()) {
        return Some(c.to_string());
    }
    title_path(shell_title).map(str::to_string)
}

/// The path inside a console title, or `None` when the title is a name.
///
/// The `Administrator: ` prefix an elevated Windows console puts in front of
/// the path is dropped first; a title with no path separator is a name.
fn title_path(title: &str) -> Option<&str> {
    let t = title.trim();
    let t = t.strip_prefix("Administrator: ").unwrap_or(t);
    if t.contains('\\') || t.contains('/') {
        Some(t)
    } else {
        None
    }
}

/// A program's file stem: `pwsh.exe` → `pwsh`, `/bin/bash` → `bash`.
fn program_stem(program: &str) -> Option<String> {
    let name = program.rsplit(['/', '\\']).next()?;
    let stem = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}

/// The executable's stem when a path ends in one: `…\cmd.exe` → `cmd`.
fn exe_stem(path: &str) -> Option<String> {
    let last = path.rsplit(['/', '\\']).next()?;
    if last.to_ascii_lowercase().ends_with(".exe") {
        let stem = &last[..last.len() - 4];
        if stem.is_empty() {
            None
        } else {
            Some(stem.to_string())
        }
    } else {
        None
    }
}

/// The last non-empty component of a path.
fn last_component(path: &str) -> Option<String> {
    path.rsplit(['/', '\\'])
        .find(|c| !c.is_empty())
        .map(str::to_string)
}

/// The folder a path names: its last component, or the **parent** when the
/// last component is an executable (`…\system32\cmd.exe` → `system32`).
fn path_folder(path: &str) -> Option<String> {
    let last = last_component(path)?;
    if last.to_ascii_lowercase().ends_with(".exe") {
        let trimmed = path.trim_end_matches(['/', '\\']);
        let parent = &trimmed[..trimmed.len() - last.len()];
        last_component(parent)
    } else {
        Some(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_first_and_shifts_every_session_tab_up() {
        assert_eq!(
            tab_list(true, 2, Pages::default()),
            vec![TabKind::Home, TabKind::Session(0), TabKind::Session(1)]
        );
        assert_eq!(
            tab_list(false, 2, Pages::default()),
            vec![TabKind::Session(0), TabKind::Session(1)]
        );
    }

    #[test]
    fn a_tab_index_out_of_range_names_no_tab() {
        assert_eq!(tab_at(true, 2, Pages::default(), 3), None);
        assert_eq!(tab_at(false, 2, Pages::default(), 2), None);
        assert_eq!(
            tab_at(true, 0, Pages::default(), 1),
            None,
            "no session tabs, so no session tab"
        );
        assert_eq!(tab_at(true, 0, Pages::default(), 0), Some(TabKind::Home));
    }

    #[test]
    fn tab_of_session_is_the_inverse_of_tab_at() {
        for home in [false, true] {
            for tabs in 0..4 {
                for s in 0..tabs {
                    let tab = tab_of_session(home, s);
                    assert_eq!(
                        tab_at(home, tabs, Pages::default(), tab),
                        Some(TabKind::Session(s)),
                        "home={home} tabs={tabs} session={s}"
                    );
                }
            }
        }
    }

    #[test]
    fn closing_the_active_tab_shows_what_took_its_place() {
        // Three tabs, the middle one active: after closing it, the tab that slid
        // into its place is what is showing.
        assert_eq!(active_after_close(false, 3, Pages::default(), 1, 1), 1);
        assert_eq!(active_after_close(true, 3, Pages::default(), 2, 2), 2);
    }

    #[test]
    fn closing_a_tab_before_the_active_one_keeps_the_same_tab_showing() {
        assert_eq!(active_after_close(false, 3, Pages::default(), 2, 0), 1);
        assert_eq!(active_after_close(true, 3, Pages::default(), 3, 1), 2);
    }

    #[test]
    fn closing_the_last_tab_never_answers_below_the_floor() {
        // Home off: the last tab goes and there is no tab left, so the answer is the
        // only index there is — the window's closing is `close_pane`'s return value,
        // not this number.
        assert_eq!(active_after_close(false, 1, Pages::default(), 0, 0), 0);
        // Home on: the answer is **Home**, which is tab 0 and still exists.
        assert_eq!(active_after_close(true, 1, Pages::default(), 1, 0), 0);
        // And Home itself, closed-session or not, never moves.
        assert_eq!(active_after_close(true, 3, Pages::default(), 0, 2), 0);
        assert_eq!(active_after_close(true, 0, Pages::default(), 0, 0), 0);
    }

    #[test]
    fn a_path_title_becomes_the_shell_and_the_last_folder() {
        // The program the pane runs names the shell; the title's path the folder.
        assert_eq!(
            local_tab_name(Some("pwsh"), "C:\\Users\\user\\emuterra", None),
            Some("pwsh — emuterra".to_string())
        );
        // The program's own `.exe` suffix is dropped.
        assert_eq!(
            local_tab_name(Some("pwsh.exe"), "C:\\Users\\user\\emuterra", None),
            Some("pwsh — emuterra".to_string())
        );
        // The working directory the shell reports is the folder.
        assert_eq!(
            local_tab_name(
                Some("pwsh"),
                "C:\\Users\\user",
                Some("C:\\Users\\user\\emuterra")
            ),
            Some("pwsh — emuterra".to_string())
        );
        // An elevated console's prefix is dropped.
        assert_eq!(
            local_tab_name(
                Some("pwsh"),
                "Administrator: C:\\Users\\user\\emuterra",
                None
            ),
            Some("pwsh — emuterra".to_string())
        );
        // No program: the executable the title names is the shell, and its
        // parent is the folder.
        assert_eq!(
            local_tab_name(None, "C:\\WINDOWS\\system32\\cmd.exe", None),
            Some("cmd — system32".to_string())
        );
        // A Unix path reads the same way.
        assert_eq!(
            local_tab_name(Some("/bin/bash"), "/home/user/emuterra", None),
            Some("bash — emuterra".to_string())
        );
    }

    #[test]
    fn a_meaningful_title_is_not_a_path_and_is_kept() {
        assert_eq!(local_tab_name(Some("pwsh"), "build log", None), None);
        assert_eq!(local_tab_name(None, "", None), None);
    }

    #[test]
    fn the_tooltip_path_is_the_directory_or_the_titles_path() {
        assert_eq!(
            local_tab_path("C:\\Users\\user\\emuterra", None),
            Some("C:\\Users\\user\\emuterra".to_string())
        );
        assert_eq!(
            local_tab_path("build log", Some("/home/user/emuterra")),
            Some("/home/user/emuterra".to_string())
        );
        assert_eq!(local_tab_path("build log", None), None);
    }
}
