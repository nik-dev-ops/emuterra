//! The view model's **own** tests.
//!
//! ## Why this crate needs tests of its own
//!
//! `emuterra-viewmodel` holds the rules the window answers from: the file
//! pane, the transfer queue, the session tree. Until now they were proved
//! only from `emuterra-ui`'s test folder, which means
//!
//! * `cargo test -p emuterra-viewmodel` proved **nothing** about the rules the
//!   crate is for, and
//! * the rules had no direct guard at all.
//!
//! These tests are the **crate's own**: they call the view model directly, with
//! no window and no drawing, so they are the same on every machine.
//!
//! The window's own tests stay where they are: they prove the window's own
//! wiring (the pane of the window, the tree of the window). These prove the
//! **rules**, and the rules are this crate's.

use emuterra_viewmodel::file_pane::{Entry, FilePane, SelectMode, SortColumn, ViewMode};

/// The names of the rows the pane shows, in order.
fn names(pane: &FilePane) -> Vec<String> {
    pane.rows()
        .iter()
        .map(|row| row.entry.name.clone())
        .collect()
}

/// A pane holding the given names, in the given order.
fn pane_of(names: &[&str]) -> FilePane {
    let mut pane = FilePane::new();
    pane.set_entries(names.iter().map(|name| Entry::file(*name)).collect());
    pane
}

#[test]
fn a_new_listing_clears_the_selection_because_it_is_a_different_folder() {
    let mut pane = pane_of(&["a.txt", "b.txt"]);
    assert!(pane.select_visible(0, SelectMode::Plain));
    assert_eq!(pane.selection_len(), 1);
    // A **new** listing says nothing about the old one's rows.
    pane.set_entries(vec![Entry::file("c.txt")]);
    assert_eq!(
        pane.selection_len(),
        0,
        "the selection of the old folder survived into the new one"
    );
}

#[test]
fn a_re_listing_keeps_the_rows_that_are_still_there_selected() {
    let mut pane = pane_of(&["a.txt", "b.txt", "c.txt"]);
    assert!(pane.select_visible(0, SelectMode::Plain));
    assert!(pane.select_visible(2, SelectMode::Toggle));
    assert_eq!(pane.selection_len(), 2);
    // The same folder, read again, with one file **gone** and one **new**.
    pane.relist(vec![
        Entry::file("a.txt"),
        Entry::file("c.txt"),
        Entry::file("d.txt"),
    ]);
    let selected: Vec<String> = pane
        .rows()
        .iter()
        .filter(|row| pane.is_selected(row.id))
        .map(|row| row.entry.name.clone())
        .collect();
    assert_eq!(
        selected,
        vec!["a.txt".to_string(), "c.txt".to_string()],
        "the rows that are still there are still the chosen ones"
    );
}

#[test]
fn a_re_listing_matches_the_rows_by_name_and_not_by_their_position() {
    // The pane's own id is the entry's **position** in the listing, and a
    // listing that gained a file moved every id after it. The rule matches by
    // **name** for exactly that reason.
    let mut pane = pane_of(&["a.txt", "b.txt"]);
    assert!(pane.select_visible(1, SelectMode::Plain));
    let chosen = pane.cursor().map(|row| row.entry.name.clone());
    assert_eq!(chosen.as_deref(), Some("b.txt"));
    // A file lands **before** it: every id after it moves.
    pane.relist(vec![
        Entry::file("a.txt"),
        Entry::file("aa.txt"),
        Entry::file("b.txt"),
    ]);
    let cursor = pane.cursor().map(|row| row.entry.name.clone());
    assert_eq!(
        cursor.as_deref(),
        Some("b.txt"),
        "the cursor followed the row by name, not by position"
    );
}

#[test]
fn directories_come_first_whatever_the_column_is() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![
        Entry::file("a.txt"),
        Entry::dir("b-dir"),
        Entry::file("c.txt"),
    ]);
    pane.sort_by(SortColumn::Name);
    assert_eq!(
        names(&pane),
        vec![
            "b-dir".to_string(),
            "a.txt".to_string(),
            "c.txt".to_string()
        ],
        "the directory is not first in a name sort"
    );
}

#[test]
fn the_view_mode_and_the_sort_column_survive_a_round_trip_through_their_names() {
    for column in [
        SortColumn::Name,
        SortColumn::Size,
        SortColumn::Date,
        SortColumn::Type,
    ] {
        assert_eq!(SortColumn::parse(column.as_str()), column);
    }
    for mode in [ViewMode::Details, ViewMode::List, ViewMode::LargeIcons] {
        assert_eq!(ViewMode::parse(mode.as_str()), mode);
    }
    // A value this build does not know is the default, and not a fault: the
    // schema refuses it before the model is ever asked.
    assert_eq!(ViewMode::parse("whatever"), ViewMode::Details);
    assert_eq!(SortColumn::parse("whatever"), SortColumn::Name);
}

#[test]
fn type_to_jump_moves_to_the_first_name_with_that_prefix_ignoring_case() {
    let mut pane = pane_of(&["alpha.txt", "Beta.txt", "bravo", "charlie"]);
    assert!(pane.jump_to_prefix("br"));
    assert_eq!(pane.cursor().expect("a cursor").entry.name, "bravo");
    assert!(pane.jump_to_prefix("BE"));
    assert_eq!(pane.cursor().expect("a cursor").entry.name, "Beta.txt");
    assert!(!pane.jump_to_prefix("zz"), "no match moves nothing");
    assert_eq!(pane.cursor().expect("a cursor").entry.name, "Beta.txt");
    assert!(!pane.jump_to_prefix(""));
}

#[test]
fn insert_toggles_the_row_and_moves_down_keeping_the_selection() {
    let mut pane = pane_of(&["a", "b", "c"]);
    // `move_cursor` selects the row it lands on (`a`); Insert toggles that row
    // off, then `b` on, then `c` on (the cursor stays on the last row).
    pane.move_cursor(0);
    pane.toggle_selection_and_advance();
    pane.toggle_selection_and_advance();
    pane.toggle_selection_and_advance();
    let selected: Vec<String> = pane
        .rows()
        .iter()
        .filter(|row| pane.is_selected(row.id))
        .map(|row| row.entry.name.clone())
        .collect();
    assert_eq!(selected.len(), 2, "{selected:?}");
    assert_eq!(pane.cursor().expect("a cursor").entry.name, "c");
}

/// The Files page's index is a position in `rows()`, not a window from the
/// scroll: `select_at` selects that row whatever the scroll, and the cursor
/// position reads back in the same space.
#[test]
fn select_at_and_cursor_pos_share_one_absolute_index_space() {
    let owned: Vec<String> = (0..40).map(|i| format!("f{i:02}")).collect();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut pane = pane_of(&refs);
    pane.scroll_to(12);
    assert!(pane.select_at(15, SelectMode::Plain));
    assert_eq!(pane.cursor().map(|r| r.entry.name.as_str()), Some("f15"));
    assert_eq!(pane.cursor_pos(), Some(15));
    assert!(pane.is_selected(pane.rows()[15].id));
    assert_eq!(pane.selection_len(), 1);
    // The sidebar's windowed rows still add the scroll.
    assert!(pane.select_visible(0, SelectMode::Plain));
    assert_eq!(pane.cursor_pos(), Some(12));
    assert!(
        !pane.select_at(40, SelectMode::Plain),
        "past the end: nothing"
    );
}
