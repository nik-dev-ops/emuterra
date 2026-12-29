//! The **command palette** — `Ctrl+Shift+Y` (`ui.command_palette_key`).
//!
//! A search field over built actions and the window's destinations: saved hosts,
//! open tabs and panes, settings, and recently closed SSH destinations.
//!
//! * A row that is `ChromeAction::NotBuilt` is **skipped** — a palette entry
//!   that does nothing is a row that lies.
//! * `ChromeAction::OpenMenu` is skipped too: it opens a drop-down, which is
//!   the menu bar's own job, not a command.
//! * Entries are de-duplicated **by action**, the first one (menu order) wins.
//! * Typing filters by result name, type and detail; actions also match their
//!   English label (`emuterra_session::i18n::english_text`).
//! * `Enter` runs the chosen entry through
//!   `TerminalApp::run_chrome_action_value` and closes the palette.
//!
//! Chord: `Ctrl+Shift+P` is quick connect's and `Ctrl+Shift+Space` is copy
//! mode's, so the palette's default is `Ctrl+Shift+Y`, free in every table.

use emuterra_session::tr;

use crate::chrome::{ChromeAction, TOOLBAR_ACTIONS};
use crate::field::Field;
use crate::menu_bar::{Chord, MENUS};
use crate::modal::{ListItem, Modal, ModalRow};

/// The panel's title.
pub const TITLE: &str = "command-palette.title";
/// The key of the search field.
pub const QUERY_KEY: &str = "command-palette.query";
/// The key of the list (the activation a list answer carries).
pub const LIST_KEY: &str = "command-palette";
/// What the list says when nothing matches.
pub const EMPTY: &str = "command-palette.empty";

/// The kind of result, also shown in its detail column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Action(ChromeAction),
    Host(String),
    Recent(String),
    Tab(usize),
    Pane(usize),
    Setting(&'static str),
}

/// One command of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The label as the menu or toolbar draws it, in the reader's language.
    pub label: String,
    /// The English label, for searching.
    pub english: String,
    /// The chord printed beside it, if the row has one.
    pub chord: Option<String>,
    /// The visible typed group, such as Action or Setting.
    pub kind_label: String,
    /// Additional searchable terms and contextual detail.
    pub detail: String,
    /// What choosing it does.
    pub target: Target,
}

/// Strips a `&` mnemonic marker from a catalogue value.
fn plain(text: &str) -> String {
    emuterra_session::i18n::split_marker(text).text
}

/// The actions no menu lists.
const UNLISTED: [(&str, ChromeAction, Chord); 3] = [
    (
        "command-palette.find-in-scrollback",
        ChromeAction::FindInScrollback,
        Chord::Find,
    ),
    (
        "context.reopen-closed-tab",
        ChromeAction::ReopenClosedTab,
        // The new-tab key reopens while there is a closed tab.
        Chord::NewTab,
    ),
    (
        "command-palette.broadcast",
        ChromeAction::ToggleBroadcast,
        Chord::Broadcast,
    ),
];

/// Every built action, from the tables, de-duplicated by action.
pub fn action_entries(bindings: &crate::app::Bindings) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut push = |entry: Entry| {
        if matches!(
            entry.target,
            Target::Action(
                ChromeAction::NotBuilt(_)
                    | ChromeAction::OpenMenu
                    | ChromeAction::ShowCommandPalette
            )
        ) {
            return;
        }
        // A second name of an action already listed is searched, not repeated.
        if let Some(listed) = out.iter_mut().find(|e| e.target == entry.target) {
            listed.english = format!("{}\n{}\n{}", listed.english, entry.english, entry.label);
            return;
        }
        out.push(entry);
    };
    for menu in MENUS.iter() {
        for row in menu.entries {
            push(Entry {
                label: plain(&tr!(row.label_key)),
                english: emuterra_session::i18n::english_text(row.label_key)
                    .map(|t| plain(&t))
                    .unwrap_or_default(),
                chord: row.chord.map(|c| c.text(bindings)),
                kind_label: tr!("command-palette.kind-action"),
                detail: String::new(),
                target: Target::Action(row.action),
            });
        }
    }
    for (key, action, chord) in UNLISTED {
        push(Entry {
            label: plain(&tr!(key)),
            english: emuterra_session::i18n::english_text(key)
                .map(|t| plain(&t))
                .unwrap_or_default(),
            chord: Some(chord.text(bindings)),
            kind_label: tr!("command-palette.kind-action"),
            detail: String::new(),
            target: Target::Action(action),
        });
    }
    for (key, action, _) in TOOLBAR_ACTIONS.iter() {
        push(Entry {
            label: plain(&tr!(key)),
            english: emuterra_session::i18n::english_text(key)
                .map(|t| plain(&t))
                .unwrap_or_default(),
            chord: None,
            kind_label: tr!("command-palette.kind-action"),
            detail: String::new(),
            target: Target::Action(*action),
        });
    }
    out
}

/// The indices of `entries` that match `query` (all of them for a blank one).
pub fn filter(entries: &[Entry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            q.is_empty()
                || e.label.to_lowercase().contains(&q)
                || e.english.to_lowercase().contains(&q)
                || e.kind_label.to_lowercase().contains(&q)
                || e.detail.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The palette's state: all entries, the shown subset and the query shown.
#[derive(Debug, Clone)]
pub struct State {
    pub all: Vec<Entry>,
    pub shown: Vec<usize>,
    pub query: String,
}

impl State {
    /// A palette over `all`, showing everything.
    pub fn new(all: Vec<Entry>) -> State {
        let shown = filter(&all, "");
        State {
            all,
            shown,
            query: String::new(),
        }
    }

    /// The list rows for the shown entries.
    pub fn items(&self) -> Vec<ListItem> {
        self.shown
            .iter()
            .map(|&i| {
                let e = &self.all[i];
                let mut detail = e.kind_label.clone();
                if !e.detail.is_empty() {
                    detail.push_str(" · ");
                    detail.push_str(&e.detail);
                }
                if let Some(chord) = &e.chord {
                    if !detail.is_empty() {
                        detail.push_str(" · ");
                    }
                    detail.push_str(chord);
                }
                ListItem::new(e.label.clone(), detail)
            })
            .collect()
    }

    /// The entry the list index `index` names, if any.
    pub fn entry_at(&self, index: usize) -> Option<&Entry> {
        self.shown.get(index).and_then(|&i| self.all.get(i))
    }

    /// The panel: the search field and the list.
    pub fn modal(&self) -> Modal {
        let empty = crate::empty_states::empty_state(crate::empty_states::ListId::CommandPalette);
        let mut rows = vec![
            ModalRow::Input {
                key: QUERY_KEY.to_string(),
                label: tr!(QUERY_KEY),
                field: Field::default(),
            },
            ModalRow::list_with_empty(LIST_KEY, self.items(), empty.sentence),
        ];
        if self.shown.is_empty() {
            if let Some(action) = empty.action {
                rows.push(ModalRow::Text(action));
            }
        }
        Modal::new(tr!(TITLE), rows).with_help_kind("command-palette-modal")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(label: &str, english: &str) -> Entry {
        Entry {
            label: label.into(),
            english: english.into(),
            chord: None,
            kind_label: "Action".into(),
            detail: String::new(),
            target: Target::Action(ChromeAction::Quit),
        }
    }

    #[test]
    fn filter_matches_label_or_english_case_insensitively() {
        let all = vec![e("Podešavanja", "Settings"), e("Izlaz", "Quit")];
        assert_eq!(filter(&all, ""), vec![0, 1]);
        assert_eq!(filter(&all, "SETT"), vec![0]);
        assert_eq!(filter(&all, "izl"), vec![1]);
        assert!(filter(&all, "zzz").is_empty());
    }
}
