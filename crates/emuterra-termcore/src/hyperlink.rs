//! The hyperlinks of `OSC 8` — the table, the ids and the link itself.
//!
//! ## Why a table and not a URL in every cell
//!
//! `OSC 8` is `OSC 8 ; params ; URI ST`, and the URI is **arbitrarily long**:
//! `ls --hyperlink=auto` puts a whole `file://` URL in every line it prints,
//! and a program that prints a thousand of them would put a thousand copies of
//! the same string into the grid. So the **cell carries an id** and the grid
//! owns a table of `id -> link`, the same shape a real terminal uses.
//!
//! ## Why the table is capped
//!
//! The table is **untrusted input**: a program can emit a million distinct
//! links, and a table that grows with them is a program that can make the
//! terminal allocate a million strings. So the table holds at most
//! `terminal.hyperlink_table_max` entries (4096 by default) and the **oldest**
//! entry is evicted when a new one arrives.
//!
//! Evicting an entry does **not** change the link a cell points at: the cell
//! keeps its id, the id is simply no longer in the table, and the cell has no
//! link any more. That is the safe direction — a link that changes under the
//! pointer is worse than a link that is gone.
//!
//! ## The id and the `id=` parameter
//!
//! Two things are called an id here and they are **not** the same:
//!
//! * the **table id** — a number this crate hands out, and what a cell
//!   carries;
//! * the **`id=` parameter** — a name the *program* gave the link, in the
//!   `params` of the `OSC 8` sequence.
//!
//! A program that uses the same `id=` twice means "the same link": the second
//! sequence **joins** the first one's entry, so both spans carry one id and
//! resolve to one target. The **first** URL wins, because a link whose target
//! changes under the pointer is the thing this feature must not do.

use std::collections::{HashMap, VecDeque};

/// The default number of links the table holds at most.
///
/// It is the schema's `terminal.hyperlink_table_max` default (4096) and it
/// lives here for the same reason [`crate::DEFAULT_SCROLLBACK_LINES`] does:
/// this crate is a **lower** layer and must not depend on `emuterra-session`,
/// so the default is here, the source is one, and `session` reads it through
/// this constant rather than restating it.
pub const DEFAULT_TABLE_MAX: usize = 4096;

/// A hyperlink: what a program pointed at, and the name it gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The target — the URI of the `OSC 8` sequence, as it was written.
    pub url: String,
    /// The value of the `id=` parameter, or empty when the program gave none.
    pub id_param: String,
}

impl Link {
    /// A link with no `id=`.
    pub fn new(url: impl Into<String>) -> Self {
        Link {
            url: url.into(),
            id_param: String::new(),
        }
    }
}

/// The table of the links a program has opened.
///
/// The **oldest** entry is evicted when the table is full. `max` is
/// `terminal.hyperlink_table_max`.
#[derive(Clone, Debug)]
pub struct HyperlinkTable {
    /// The links, by the id a cell carries.
    entries: HashMap<u32, Link>,
    /// The ids in the order they were opened — the eviction order.
    order: VecDeque<u32>,
    /// The ids by the `id=` parameter, so that the same name joins one entry.
    by_param: HashMap<String, u32>,
    /// How many entries the table holds at most.
    max: usize,
    /// The id the next new link gets.
    next_id: u32,
}

impl HyperlinkTable {
    /// A table that holds at most `max` entries.
    pub fn new(max: usize) -> Self {
        HyperlinkTable {
            entries: HashMap::new(),
            order: VecDeque::new(),
            by_param: HashMap::new(),
            max,
            next_id: 1,
        }
    }

    /// How many entries the table holds at most.
    pub fn max(&self) -> usize {
        self.max
    }

    /// Changes the ceiling. A table that is over the new ceiling is trimmed
    /// at once — the oldest entries go — so that the ceiling is a fact and not
    /// a wish.
    pub fn set_max(&mut self, max: usize) {
        self.max = max;
        while self.entries.len() > self.max {
            self.evict_oldest();
        }
    }

    /// How many entries the table holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The link with this id.
    pub fn get(&self, id: u32) -> Option<&Link> {
        self.entries.get(&id)
    }

    /// The id of the link with this `id=` parameter.
    pub fn id_of_param(&self, id_param: &str) -> Option<u32> {
        self.by_param.get(id_param).copied()
    }

    /// Opens a link and returns the id a cell carries.
    ///
    /// The **same `id=`** joins the entry that is already there: the id is the
    /// one that was handed out the first time, and the URL that was written
    /// first is the one that stays.
    pub fn insert(&mut self, url: impl Into<String>, id_param: impl Into<String>) -> u32 {
        let url = url.into();
        let id_param = id_param.into();
        if !id_param.is_empty() {
            if let Some(id) = self.by_param.get(&id_param) {
                return *id;
            }
        }
        // The table is full: the **oldest** entry goes. A cell that still
        // carries its id simply has no link any more.
        while self.entries.len() >= self.max {
            if self.max == 0 {
                break;
            }
            self.evict_oldest();
        }
        if self.max == 0 {
            return 0;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        // `0` is "no link", so it is never handed out.
        if self.next_id == 0 {
            self.next_id = 1;
        }
        self.entries.insert(
            id,
            Link {
                url,
                id_param: id_param.clone(),
            },
        );
        self.order.push_back(id);
        if !id_param.is_empty() {
            self.by_param.insert(id_param, id);
        }
        id
    }

    /// Drops the oldest entry.
    fn evict_oldest(&mut self) {
        let Some(id) = self.order.pop_front() else {
            return;
        };
        if let Some(link) = self.entries.remove(&id) {
            if !link.id_param.is_empty() {
                self.by_param.remove(&link.id_param);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_kept_and_found_again() {
        let mut table = HyperlinkTable::new(16);
        let id = table.insert("https://example.com/a", "");
        assert_eq!(
            table.get(id).map(|l| l.url.as_str()),
            Some("https://example.com/a")
        );
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn the_same_id_parameter_joins_one_entry() {
        let mut table = HyperlinkTable::new(16);
        let first = table.insert("https://example.com/a", "id=one");
        let second = table.insert("https://example.com/a", "id=one");
        assert_eq!(first, second, "the same `id=` is one entry");
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn the_oldest_entry_is_evicted_when_the_table_is_full() {
        let mut table = HyperlinkTable::new(2);
        let first = table.insert("https://example.com/1", "");
        let second = table.insert("https://example.com/2", "");
        let third = table.insert("https://example.com/3", "");
        assert_eq!(table.len(), 2, "the table is capped");
        assert!(table.get(first).is_none(), "the oldest is gone");
        assert!(table.get(second).is_some());
        assert!(table.get(third).is_some());
    }

    #[test]
    fn a_million_links_leave_the_table_at_its_cap() {
        let mut table = HyperlinkTable::new(4096);
        for i in 0..1_000_000 {
            table.insert(format!("https://example.com/{i}"), "");
        }
        assert_eq!(table.len(), 4096, "the table is at its cap");
        assert_eq!(table.max(), 4096);
    }
}
