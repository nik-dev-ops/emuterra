//! The session tree's **own** tests.
//!
//! The tree is the sidebar's model: a flat list of rows with a depth, the
//! grouping rule that puts aliases in folders, and the collapse view. The
//! rules are this crate's, so they are proved here — without a window and
//! without a drawing.

use emuterra_viewmodel::tree::{self, RowKind, TreeRow};

/// The labels of the rows, in order.
fn labels(rows: &[TreeRow]) -> Vec<String> {
    rows.iter().map(|row| row.label.clone()).collect()
}

#[test]
fn the_group_of_an_alias_is_its_first_word_with_a_capital_letter() {
    // `svc-app-hz` is the group **Svc** and not `Svc-app`: the project token
    // is the first word, and only its first letter is changed.
    assert_eq!(tree::group_of("svc-app-hz"), "Svc");
    assert_eq!(tree::group_of("web-1"), "Web");
    assert_eq!(tree::group_of("gw5"), "Gw5");
    // An alias with no dash is its own group.
    assert_eq!(tree::group_of("alone"), "Alone");
}

#[test]
fn a_wildcard_is_not_a_session_and_never_reaches_the_tree() {
    // `Host *` in the ssh config is a pattern, not a host: a row for it could
    // not be connected to.
    let aliases = vec![
        "web-1".to_string(),
        "Host *".to_string(),
        "*.example".to_string(),
        "web-2".to_string(),
    ];
    let rows = tree::session_tree(&aliases, None);
    let labels = labels(&rows);
    assert!(
        !labels.iter().any(|label| label.contains('*')),
        "a wildcard reached the tree: {labels:?}"
    );
    assert!(labels.iter().any(|label| label == "web-1"));
    assert!(labels.iter().any(|label| label == "web-2"));
}

#[test]
fn the_groups_are_sorted_and_the_open_session_s_group_comes_first() {
    let aliases = vec!["web-1".to_string(), "app-1".to_string(), "db-1".to_string()];
    let rows = tree::session_tree(&aliases, Some("db-1"));
    let groups: Vec<String> = rows
        .iter()
        .filter(|row| matches!(row.kind, RowKind::Folder { .. }) && row.depth == 1)
        .map(|row| row.label.clone())
        .collect();
    assert_eq!(
        groups,
        vec!["Db".to_string(), "App".to_string(), "Web".to_string()],
        "the open session's group is not first, or the groups are not sorted"
    );
}

#[test]
fn a_collapsed_folder_hides_its_rows_and_the_flag_is_derived() {
    let aliases = vec!["web-1".to_string(), "web-2".to_string()];
    let rows = tree::session_tree(&aliases, None);
    let visible = tree::visible_rows(&rows, &["Web".to_string()]);
    let visible_labels = labels(&visible);
    assert!(
        !visible_labels.iter().any(|label| label == "web-1"),
        "a collapsed folder still shows its rows: {visible_labels:?}"
    );
    // The flag is **derived** from the collapsed list, and not flipped by the
    // caller: an even number of toggles cannot open the folder by accident.
    let open_again = tree::visible_rows(&rows, &[]);
    let open_labels = labels(&open_again);
    assert!(open_labels.iter().any(|label| label == "web-1"));
    assert!(open_labels.iter().any(|label| label == "web-2"));
}

#[test]
fn a_folder_says_how_many_hosts_are_under_it() {
    let aliases = vec![
        "web-1".to_string(),
        "web-2".to_string(),
        "app-1".to_string(),
    ];
    let rows = tree::session_tree(&aliases, None);
    assert_eq!(tree::hosts_under(&rows, "Web"), 2);
    assert_eq!(tree::hosts_under(&rows, "App"), 1);
    // A folder that is not there counts nothing.
    assert_eq!(tree::hosts_under(&rows, "Nope"), 0);
    // The count is **not** in the label: the filter matches on the label, and
    // a folder that carried the number would match every needle.
    assert!(labels(&rows).iter().all(|label| !label.contains('(')));
}

#[test]
fn the_badges_a_row_does_not_draw_are_summarized_by_the_plus_n() {
    let mut row = tree::session_tree(&["web-1".to_string()], None)
        .into_iter()
        .find(|row| row.label == "web-1")
        .expect("the row");
    row.tags = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    let tags = tree::tree_tags(&row);
    assert_eq!(tags.drawn, &["a".to_string(), "b".to_string()]);
    assert_eq!(tags.hidden, 1);
    assert_eq!(tree::plus_n(tags.hidden), "+1");
}
