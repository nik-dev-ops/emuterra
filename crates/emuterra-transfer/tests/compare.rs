//! The tree comparison and the sync plan.
//!
//! The tests, including the rules that need their own:
//!
//! * the removals come **files before their directories**;
//! * the comparison is **by hash** when both sides carry one;
//! * a kind difference is **reported and not acted on** by the plan.

use emuterra_transfer::{
    compare, compare::Side, By, Difference, Direction, EntryKind, Node, SyncPlan, Tree,
};

/// A tree with one file of ten bytes, modified at second 1 000.
fn tree_of_one_file() -> Tree {
    let mut tree = Tree::new();
    tree.insert("notes.txt", Node::file(10, 1_000));
    tree
}

/// The paths of the sync plan's copies, as `String`s.
fn copy_paths(plan: &SyncPlan) -> Vec<String> {
    plan.copies
        .iter()
        .map(|copy| String::from_utf8_lossy(&copy.path).into_owned())
        .collect()
}

/// The paths of the sync plan's removals, as `String`s.
fn removal_paths(plan: &SyncPlan) -> Vec<String> {
    plan.removals
        .iter()
        .map(|removal| String::from_utf8_lossy(&removal.path).into_owned())
        .collect()
}

#[test]
fn identical_trees_have_no_difference() {
    let left = tree_of_one_file();
    let right = tree_of_one_file();

    let differences = compare(&left, &right, By::Size);

    assert_eq!(differences.len(), 1);
    assert!(differences[0].is_same());
    assert_eq!(differences[0].path(), b"notes.txt");
}

#[test]
fn a_file_only_on_one_side_is_named() {
    let left = tree_of_one_file();
    let right = Tree::new();

    let differences = compare(&left, &right, By::Size);

    assert_eq!(differences.len(), 1);
    match &differences[0] {
        Difference::OnlyLeft { path, kind } => {
            assert_eq!(path, b"notes.txt");
            assert_eq!(*kind, EntryKind::File);
        }
        other => panic!("expected OnlyLeft, got {other:?}"),
    }
}

#[test]
fn a_sub_second_mtime_difference_is_the_same() {
    // SFTP v3 carries `mtime` as whole seconds, so a local nanosecond mtime
    // is compared truncated. This is a protocol fact, not a tolerance
    // anybody configures.
    let mut left = Tree::new();
    left.insert("notes.txt", Node::file_at(10, 1_000, 500_000_000));
    let mut right = Tree::new();
    right.insert("notes.txt", Node::file_at(10, 1_000, 0));

    let differences = compare(&left, &right, By::Time);

    assert_eq!(differences.len(), 1);
    assert!(
        differences[0].is_same(),
        "the times differ only below a second"
    );

    // A whole second IS a difference.
    let mut later = Tree::new();
    later.insert("notes.txt", Node::file_at(10, 1_001, 0));
    let differences = compare(&left, &later, By::Time);
    match &differences[0] {
        Difference::Mtime {
            left: l, right: r, ..
        } => {
            assert_eq!(*l, 1_000);
            assert_eq!(*r, 1_001);
        }
        other => panic!("expected Mtime, got {other:?}"),
    }
}

#[test]
fn a_plan_without_delete_removes_nothing() {
    let left = Tree::new();
    let mut right = Tree::new();
    right.insert("only-here.txt", Node::file(3, 1_000));

    let differences = compare(&left, &right, By::Size);
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, false);

    assert!(
        plan.removals.is_empty(),
        "a plan without the delete flag removes nothing: {:?}",
        removal_paths(&plan)
    );
    assert!(plan.copies.is_empty());
    assert!(!plan.delete);
}

#[test]
fn a_plan_with_delete_removes_only_destination_extras() {
    let mut left = Tree::new();
    left.insert("shared.txt", Node::file(3, 1_000));
    left.insert("only-here.txt", Node::file(4, 1_000));

    let mut right = Tree::new();
    right.insert("shared.txt", Node::file(3, 1_000));
    right.insert("only-there.txt", Node::file(5, 1_000));

    let differences = compare(&left, &right, By::Size);
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, true);

    assert_eq!(removal_paths(&plan), vec!["only-there.txt".to_string()]);
    assert_eq!(copy_paths(&plan), vec!["only-here.txt".to_string()]);
    // The removal is on the destination.
    assert_eq!(plan.removals[0].side, Side::Right);
}

#[test]
fn a_file_and_a_directory_of_one_name_is_a_kind_difference_not_a_copy() {
    let mut left = Tree::new();
    left.insert("thing", Node::file(3, 1_000));
    let mut right = Tree::new();
    right.insert("thing", Node::directory(1_000));

    let differences = compare(&left, &right, By::Size);

    assert_eq!(differences.len(), 1);
    match &differences[0] {
        Difference::KindDiffers { path, left, right } => {
            assert_eq!(path, b"thing");
            assert_eq!(*left, EntryKind::File);
            assert_eq!(*right, EntryKind::Directory);
        }
        other => panic!("expected KindDiffers, got {other:?}"),
    }

    // And the plan does not turn a directory into a file behind the person's
    // back: it reports the conflict and copies nothing.
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, true);
    assert!(plan.copies.is_empty(), "{:?}", copy_paths(&plan));
    assert!(plan.removals.is_empty(), "{:?}", removal_paths(&plan));
    assert_eq!(plan.conflicts.len(), 1);
}

#[test]
fn directories_are_created_before_their_files() {
    let mut left = Tree::new();
    left.insert("dir", Node::directory(1_000));
    left.insert("dir/file.txt", Node::file(3, 1_000));
    left.insert("aaa.txt", Node::file(3, 1_000));
    let right = Tree::new();

    let differences = compare(&left, &right, By::Size);
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, false);

    assert_eq!(
        copy_paths(&plan),
        vec![
            "dir".to_string(),
            "aaa.txt".to_string(),
            "dir/file.txt".to_string(),
        ],
        "the directory comes before the file inside it"
    );
    // And the directory is a directory, not a file to be copied.
    assert_eq!(plan.copies[0].kind, EntryKind::Directory);
}

#[test]
fn removals_remove_files_before_their_directories() {
    let mut left = Tree::new();
    left.insert("dir", Node::directory(1_000));
    let mut right = Tree::new();
    right.insert("dir", Node::directory(1_000));
    right.insert("dir/file.txt", Node::file(3, 1_000));
    right.insert("other.txt", Node::file(3, 1_000));

    let differences = compare(&left, &right, By::Size);
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, true);

    assert_eq!(
        removal_paths(&plan),
        vec!["dir/file.txt".to_string(), "other.txt".to_string()],
        "the file comes before the directory that holds it"
    );
}

#[test]
fn a_hash_is_compared_when_both_sides_carry_one() {
    let mut left = Tree::new();
    left.insert("notes.txt", Node::file(10, 1_000).with_hash(vec![1, 2, 3]));
    let mut right = Tree::new();
    right.insert("notes.txt", Node::file(10, 1_000).with_hash(vec![1, 2, 4]));

    let differences = compare(&left, &right, By::Hash);
    match &differences[0] {
        Difference::Hash { path, left, right } => {
            assert_eq!(path, b"notes.txt");
            assert_eq!(left, &vec![1, 2, 3]);
            assert_eq!(right, &vec![1, 2, 4]);
        }
        other => panic!("expected Hash, got {other:?}"),
    }

    // A side with no hash falls back to the size and the time: a comparison
    // that said "different" for every file whose hash nobody computed would
    // be a comparison of nothing.
    let mut plain = Tree::new();
    plain.insert("notes.txt", Node::file(10, 1_000));
    let differences = compare(&left, &plain, By::Hash);
    assert!(differences[0].is_same(), "{:?}", differences[0]);
}

#[test]
fn a_changed_file_is_copied_from_the_source_to_the_destination() {
    let mut left = Tree::new();
    left.insert("notes.txt", Node::file(11, 1_000));
    let mut right = Tree::new();
    right.insert("notes.txt", Node::file(10, 1_000));

    let differences = compare(&left, &right, By::Size);
    let plan = SyncPlan::from(&differences, Direction::LeftToRight, false);

    assert_eq!(plan.copies.len(), 1);
    assert_eq!(plan.copies[0].from, Side::Left);
    assert_eq!(plan.copies[0].to, Side::Right);

    // The other way round, the other way round.
    let plan = SyncPlan::from(&differences, Direction::RightToLeft, false);
    assert_eq!(plan.copies[0].from, Side::Right);
    assert_eq!(plan.copies[0].to, Side::Left);
}

/// *Compare* of two folders: by name, size and time.
#[test]
fn listing_comparison_classifies_by_name_size_and_time() {
    use emuterra_transfer::{compare_listings, ListingClass};
    let mut left = Tree::new();
    let mut right = Tree::new();
    left.insert("same.txt", Node::file(10, 100));
    right.insert("same.txt", Node::file(10, 100));
    left.insert("left-only.txt", Node::file(1, 100));
    right.insert("right-only.txt", Node::file(1, 100));
    left.insert("newer-left.txt", Node::file(10, 200));
    right.insert("newer-left.txt", Node::file(10, 100));
    left.insert("newer-right.txt", Node::file(10, 100));
    right.insert("newer-right.txt", Node::file(99, 200));
    left.insert("size.txt", Node::file(10, 100));
    right.insert("size.txt", Node::file(11, 100));
    left.insert("kind", Node::file(10, 100));
    right.insert("kind", Node::directory(100));
    left.insert("dir", Node::directory(100));
    right.insert("dir", Node::directory(500));
    // A sub-second difference is the same second.
    left.insert("subsec.txt", Node::file_at(5, 100, 900_000_000));
    right.insert("subsec.txt", Node::file_at(5, 100, 100_000_000));

    let got: Vec<(String, &str)> = compare_listings(&left, &right)
        .into_iter()
        .map(|d| (String::from_utf8(d.name).unwrap(), d.class.word()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("kind".to_string(), "different"),
            ("left-only.txt".to_string(), "only-left"),
            ("newer-left.txt".to_string(), "newer-left"),
            ("newer-right.txt".to_string(), "newer-right"),
            ("right-only.txt".to_string(), "only-right"),
            ("size.txt".to_string(), "different"),
        ]
    );
    assert_eq!(ListingClass::OnlyLeft.word(), "only-left");
}
