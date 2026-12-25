//! **What a pending value is** — the one copy of the rule every editing surface
//! answers with.
//!
//! Both ask the same question — *is this typed value a change worth
//! committing?* — and a second copy of the answer is a copy that drifts: the
//! page would drop a value the sheet keeps, or the other way round, and the two
//! surfaces would commit different things for the same keystrokes.
//!
//! ## Why the rule is here and not on either surface
//!
//! Because it is about **the value**, not the map, the page or the schema. It
//! takes two strings and answers one; it knows nothing about `pending`,
//! `SettingsPage` or `Spec`. That is what lets the sheet — which has none of
//! those — call it, and what makes it testable without a page.

/// A pending value is a value that **differs from what is on disk**.
///
/// A value equal to the current one is not a pending value: nothing differs,
/// so there is nothing to commit. A value equal to the **default** but
/// different from the current one **is** a pending value — the person put the
/// row back to the default, and that is a real change from what is on disk.
///
/// The return is the asked value itself, because every caller keeps what the
/// person typed: the Settings page stores it in
/// [`crate::settings_page::SettingsPage::pending`], and F4's sheet stores it in
/// its own edit. `None` means "drop it".
///
/// The lifetime is `asked`'s and not `current`'s: the answer is a view of the
/// value that may be committed, never of the value it was compared against.
pub fn pending_value<'a>(current: &str, asked: &'a str) -> Option<&'a str> {
    (asked != current).then_some(asked)
}
