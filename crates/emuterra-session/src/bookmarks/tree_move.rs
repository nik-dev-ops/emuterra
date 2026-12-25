//! **Moving things in the tree** — what a drop in the sessions sidebar means.
//!
//! ## One rule for the window and the shell
//!
//! The sidebar's drag and drop, `emt bookmark mv` and
//! `emt folder mv` all end in [`BookmarkStore::move_items`], so the window
//! cannot allow a move the shell refuses. The window also asks
//! [`check_drop`] on every pointer step, to say *before* the button comes up
//! whether the drop would be refused; that function is the same code the write
//! runs, on a copy.
//!
//! ## The rules
//!
//! * A **bookmark** dropped *into* a folder goes to the **end** of it; `None`
//!   is "no folder" (the top of the tree).
//! * A bookmark dropped *before* or *after* another bookmark takes that
//!   bookmark's folder and its place, which is the reorder: the tree lists the
//!   bookmarks of a folder in the file's order.
//! * A **folder** dropped into a folder is re-parented: its sub-folders and
//!   its bookmarks go with it (the rewrite is the one a rename does). A folder
//!   dropped *beside* a bookmark goes into that bookmark's folder.
//! * A folder dropped *before* or *after* another folder becomes its sibling
//!   and takes that place: the `[[folder]]` entries of the siblings are written
//!   in the new order (an entry is added for a sibling that had none), which is
//!   the order the tree reads ([`crate::tree_order::manual_order`]).
//! * A folder is **never** dropped into itself or into one of its own
//!   descendants, and never onto a path that is already a folder.
//! * A move that would change nothing answers `Ok(false)` and writes nothing.
//!
//! The moves are applied to a copy first and the file is written only when the
//! whole drag was accepted, so a drag of several items is all or nothing.

use super::{folder_segments, normalise_folder, Bookmark, BookmarkStore, Folder, FOLDER_SEPARATOR};
use crate::ConfigError;

/// What is being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dragged {
    /// A bookmark, by name.
    Bookmark(String),
    /// A folder, by its full path (`B/C`).
    Folder(String),
}

/// Where it is dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropAt {
    /// Into a folder, at the end of it. `None` is "no folder".
    Into(Option<String>),
    /// Before the named bookmark, in its folder.
    Before(String),
    /// After the named bookmark, in its folder.
    After(String),
    /// Before the folder with this path, among its siblings (the manual order
    /// of folders). A bookmark dropped here goes into that folder's parent.
    BeforeFolder(String),
    /// After the folder with this path, among its siblings.
    AfterFolder(String),
}

/// Why a drop is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropRefusal {
    /// Nothing was dragged.
    NothingDragged,
    /// A dragged or target bookmark is not in the file.
    NoSuchBookmark(String),
    /// A dragged or target folder is not a folder of the file.
    NoSuchFolder(String),
    /// A folder cannot go into itself or into one of its own sub-folders.
    IntoItself {
        /// The dragged folder.
        folder: String,
        /// The folder it was dropped into.
        target: String,
    },
    /// A bookmark cannot be dropped beside itself.
    OntoItself(String),
    /// The folder's place already holds a folder of that name.
    NameTaken(String),
    /// The tree is shown sorted (`ui.sidebar_sort` is not `manual`), so a
    /// place among siblings means nothing. Moving into a folder still works.
    Sorted,
}

impl std::fmt::Display for DropRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NothingDragged => write!(f, "there is nothing to move"),
            Self::NoSuchBookmark(n) => write!(f, "there is no bookmark named `{n}`"),
            Self::NoSuchFolder(p) => write!(f, "there is no folder `{p}`"),
            Self::IntoItself { folder, target } => {
                write!(
                    f,
                    "the folder `{folder}` cannot go into `{target}`, which is inside it"
                )
            }
            Self::OntoItself(n) => write!(f, "the bookmark `{n}` cannot be dropped on itself"),
            Self::NameTaken(p) => write!(f, "there is already a folder `{p}`"),
            Self::Sorted => write!(
                f,
                "the tree is sorted; choose the manual order to place items by hand"
            ),
        }
    }
}

impl std::error::Error for DropRefusal {}

/// Whether `path` is `folder` or inside it (both normalised).
fn within(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with(FOLDER_SEPARATOR))
}

/// Whether the folder `path` exists: an entry, a bookmark's group, or a folder
/// above one of those.
fn folder_exists(bookmarks: &[Bookmark], folders: &[Folder], path: &str) -> bool {
    folders
        .iter()
        .map(|f| normalise_folder(&f.path))
        .chain(
            bookmarks
                .iter()
                .filter_map(|b| b.group.as_deref())
                .map(normalise_folder),
        )
        .any(|p| within(&p, path))
}

/// Rewrites every bookmark group and folder entry at or under `old` to sit at
/// `new`. Whether anything changed.
pub(super) fn rewrite_folder_paths(
    bookmarks: &mut [Bookmark],
    folders: &mut [Folder],
    old: &str,
    new: &str,
) -> bool {
    let mut changed = false;
    let rewrite = |path: &str| -> Option<String> {
        let p = normalise_folder(path);
        within(&p, old).then(|| format!("{new}{}", &p[old.len()..]))
    };
    for b in bookmarks.iter_mut() {
        if let Some(path) = b.group.as_deref().and_then(rewrite) {
            b.group = Some(path);
            changed = true;
        }
    }
    for f in folders.iter_mut() {
        if let Some(path) = rewrite(&f.path) {
            f.path = path;
            changed = true;
        }
    }
    changed
}

/// The folder a bookmark is in, normalised; `None` for no folder.
fn group_of(b: &Bookmark) -> Option<String> {
    b.group
        .as_deref()
        .map(normalise_folder)
        .filter(|g| !g.is_empty())
}

/// Applies one drop to copies of the file's records. `Ok(changed)`.
/// The sub-folders of `parent` (`None` = the top) in the order they first
/// appear: the bookmarks' folders in the file's order, then the entries — the
/// order the tree builds them in.
pub(crate) fn natural_children(
    bookmarks: &[Bookmark],
    folders: &[Folder],
    parent: Option<&str>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let paths = bookmarks
        .iter()
        .filter_map(group_of)
        .chain(folders.iter().map(|f| normalise_folder(&f.path)));
    for path in paths {
        let segs = folder_segments(&path);
        for n in 1..=segs.len() {
            let prefix = segs[..n].join(&FOLDER_SEPARATOR.to_string());
            if crate::tree_order::parent_of(&prefix) == parent && !out.contains(&prefix) {
                out.push(prefix);
            }
        }
    }
    out
}

/// The sub-folders of `parent` in the manual order the tree shows.
pub fn folder_children(
    bookmarks: &[Bookmark],
    folders: &[Folder],
    parent: Option<&str>,
) -> Vec<String> {
    let entries: Vec<String> = folders.iter().map(|f| normalise_folder(&f.path)).collect();
    crate::tree_order::manual_order(&natural_children(bookmarks, folders, parent), &entries)
}

/// Every folder's sub-folders in the order the tree shows them.
fn tree_shape(bookmarks: &[Bookmark], folders: &[Folder]) -> Vec<(Option<String>, Vec<String>)> {
    let mut out = vec![(None, folder_children(bookmarks, folders, None))];
    let mut i = 0;
    while i < out.len() {
        for c in out[i].1.clone() {
            let kids = folder_children(bookmarks, folders, Some(&c));
            out.push((Some(c), kids));
        }
        i += 1;
    }
    out
}

/// Writes `order` (the siblings of one folder, in the wanted order) into the
/// `[[folder]]` entries: an entry for every sibling, and the siblings' entries
/// in that order in the places they hold.
fn write_sibling_order(folders: &mut Vec<Folder>, order: &[String]) {
    for p in order {
        if !folders.iter().any(|f| &normalise_folder(&f.path) == p) {
            folders.push(Folder {
                path: p.clone(),
                ..Folder::default()
            });
        }
    }
    let slots: Vec<usize> = (0..folders.len())
        .filter(|&i| order.contains(&normalise_folder(&folders[i].path)))
        .collect();
    let mut taken: Vec<Folder> = order
        .iter()
        .map(|p| {
            folders
                .iter()
                .find(|f| &normalise_folder(&f.path) == p)
                .cloned()
                .expect("an entry was just made for every sibling")
        })
        .collect();
    for (slot, entry) in slots.into_iter().zip(taken.drain(..)) {
        folders[slot] = entry;
    }
}

fn apply(
    bookmarks: &mut Vec<Bookmark>,
    folders: &mut Vec<Folder>,
    dragged: &[Dragged],
    at: &DropAt,
) -> Result<bool, DropRefusal> {
    if dragged.is_empty() {
        return Err(DropRefusal::NothingDragged);
    }
    // A drop beside a bookmark that is itself dragged has no place to be.
    if let DropAt::Before(t) | DropAt::After(t) = at {
        if !bookmarks.iter().any(|b| &b.name == t) {
            return Err(DropRefusal::NoSuchBookmark(t.clone()));
        }
        if dragged
            .iter()
            .any(|d| matches!(d, Dragged::Bookmark(n) if n == t))
        {
            return Err(DropRefusal::OntoItself(t.clone()));
        }
    }
    if let DropAt::BeforeFolder(t) | DropAt::AfterFolder(t) = at {
        let t = normalise_folder(t);
        if t.is_empty() || !folder_exists(bookmarks, folders, &t) {
            return Err(DropRefusal::NoSuchFolder(t));
        }
        if dragged
            .iter()
            .any(|d| matches!(d, Dragged::Folder(p) if normalise_folder(p) == t))
        {
            return Err(DropRefusal::OntoItself(t));
        }
    }
    if let DropAt::Into(Some(t)) = at {
        let t = normalise_folder(t);
        if !t.is_empty() && !folder_exists(bookmarks, folders, &t) {
            return Err(DropRefusal::NoSuchFolder(t));
        }
    }
    let shape_before = tree_shape(bookmarks, folders);
    let before = (
        bookmarks.clone(),
        folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
    );
    // The place the next bookmark of the drag goes: it moves on, so a drag of
    // several keeps its own order.
    let mut place = at.clone();
    for item in dragged {
        match item {
            Dragged::Bookmark(name) => {
                let Some(from) = bookmarks.iter().position(|b| &b.name == name) else {
                    return Err(DropRefusal::NoSuchBookmark(name.clone()));
                };
                let mut moved = bookmarks.remove(from);
                match &place {
                    DropAt::Into(folder) => {
                        moved.group = folder
                            .as_deref()
                            .map(normalise_folder)
                            .filter(|g| !g.is_empty());
                        bookmarks.push(moved);
                    }
                    DropAt::BeforeFolder(t) | DropAt::AfterFolder(t) => {
                        moved.group =
                            crate::tree_order::parent_of(&normalise_folder(t)).map(str::to_string);
                        bookmarks.push(moved);
                    }
                    DropAt::Before(t) | DropAt::After(t) => {
                        let i = bookmarks
                            .iter()
                            .position(|b| &b.name == t)
                            .expect("the target was checked and is not dragged");
                        moved.group = group_of(&bookmarks[i]);
                        let name = moved.name.clone();
                        let after = matches!(place, DropAt::After(_));
                        bookmarks.insert(i + usize::from(after), moved);
                        if after {
                            place = DropAt::After(name);
                        }
                    }
                }
            }
            Dragged::Folder(path) => {
                let old = normalise_folder(path);
                if old.is_empty() || !folder_exists(bookmarks, folders, &old) {
                    return Err(DropRefusal::NoSuchFolder(old));
                }
                let into = match &place {
                    DropAt::Into(t) => t.as_deref().map(normalise_folder).filter(|t| !t.is_empty()),
                    DropAt::Before(t) | DropAt::After(t) => {
                        bookmarks.iter().find(|b| &b.name == t).and_then(group_of)
                    }
                    DropAt::BeforeFolder(t) | DropAt::AfterFolder(t) => {
                        crate::tree_order::parent_of(&normalise_folder(t)).map(str::to_string)
                    }
                };
                if let Some(t) = &into {
                    if within(t, &old) {
                        return Err(DropRefusal::IntoItself {
                            folder: old,
                            target: t.clone(),
                        });
                    }
                }
                let leaf = folder_segments(&old).last().copied().unwrap_or_default();
                let new = match &into {
                    Some(t) => format!("{t}{FOLDER_SEPARATOR}{leaf}"),
                    None => leaf.to_string(),
                };
                if new != old {
                    if folder_exists(bookmarks, folders, &new) {
                        return Err(DropRefusal::NameTaken(new));
                    }
                    rewrite_folder_paths(bookmarks, folders, &old, &new);
                }
                if let DropAt::BeforeFolder(t) | DropAt::AfterFolder(t) = &place {
                    let t = normalise_folder(t);
                    let mut order: Vec<String> =
                        folder_children(bookmarks, folders, into.as_deref())
                            .into_iter()
                            .filter(|p| p != &new)
                            .collect();
                    let after = matches!(place, DropAt::AfterFolder(_));
                    let i = order.iter().position(|p| p == &t).unwrap_or(order.len());
                    order.insert((i + usize::from(after)).min(order.len()), new.clone());
                    write_sibling_order(folders, &order);
                    if after {
                        place = DropAt::AfterFolder(new);
                    }
                }
            }
        }
    }
    let after = (
        bookmarks.clone(),
        folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
    );
    // An entry written only to hold an order that did not change is not a
    // change worth a write.
    if before.0 == after.0 && shape_before == tree_shape(bookmarks, folders) {
        return Ok(false);
    }
    Ok(before != after)
}

/// Whether a drop would be accepted, and whether it would change anything.
///
/// The window asks this on every pointer step; the write runs the same rules.
pub fn check_drop(
    bookmarks: &[Bookmark],
    folders: &[Folder],
    dragged: &[Dragged],
    at: &DropAt,
) -> Result<bool, DropRefusal> {
    apply(&mut bookmarks.to_vec(), &mut folders.to_vec(), dragged, at)
}

impl BookmarkStore {
    /// Moves bookmarks and folders as a drop in the sidebar does, and writes the
    /// file once — atomically, under the lock. The `bool` is whether the file
    /// changed; a refusal leaves it byte for byte what it was.
    pub fn move_items(
        &self,
        dragged: &[Dragged],
        at: &DropAt,
    ) -> Result<(Vec<Bookmark>, bool), ConfigError> {
        let mut changed = false;
        let all = self.locked_file(|f| {
            changed = apply(&mut f.bookmark, &mut f.folder, dragged, at)
                .map_err(|e| ConfigError::Io(format!("{e}; nothing was written")))?;
            Ok(changed)
        })?;
        Ok((all, changed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &str, group: &str) -> Bookmark {
        Bookmark {
            name: name.to_string(),
            hostname: "192.0.2.10".to_string(),
            group: (!group.is_empty()).then(|| group.to_string()),
            ..Bookmark::default()
        }
    }

    fn folder(path: &str) -> Folder {
        Folder {
            path: path.to_string(),
            ..Folder::default()
        }
    }

    fn names(all: &[Bookmark]) -> Vec<String> {
        all.iter()
            .map(|x| format!("{}@{}", x.name, x.group.as_deref().unwrap_or("-")))
            .collect()
    }

    fn drag(n: &str) -> Vec<Dragged> {
        vec![Dragged::Bookmark(n.to_string())]
    }

    fn sample() -> (Vec<Bookmark>, Vec<Folder>) {
        (
            vec![
                b("web-1", "PROD"),
                b("web-2", "PROD"),
                b("db-1", "PROD/db"),
                b("lab-1", "STAGING"),
                b("loose", ""),
            ],
            vec![folder("EMPTY")],
        )
    }

    #[test]
    fn a_bookmark_dropped_on_a_folder_goes_to_the_end_of_it() {
        let (mut bm, mut fo) = sample();
        let changed = apply(
            &mut bm,
            &mut fo,
            &drag("lab-1"),
            &DropAt::Into(Some("PROD".into())),
        );
        assert_eq!(changed, Ok(true));
        let prod: Vec<_> = names(&bm)
            .into_iter()
            .filter(|n| n.ends_with("@PROD"))
            .collect();
        assert_eq!(prod, ["web-1@PROD", "web-2@PROD", "lab-1@PROD"]);
    }

    #[test]
    fn a_bookmark_dropped_on_no_folder_leaves_every_folder() {
        let (mut bm, mut fo) = sample();
        apply(&mut bm, &mut fo, &drag("web-1"), &DropAt::Into(None)).unwrap();
        assert_eq!(bm.iter().find(|x| x.name == "web-1").unwrap().group, None);
    }

    #[test]
    fn a_bookmark_dropped_on_an_empty_folder_fills_it() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &drag("web-1"),
            &DropAt::Into(Some("EMPTY".into())),
        )
        .unwrap();
        assert_eq!(
            bm.iter()
                .find(|x| x.name == "web-1")
                .unwrap()
                .group
                .as_deref(),
            Some("EMPTY")
        );
    }

    #[test]
    fn a_bookmark_dropped_before_another_takes_its_folder_and_place() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &drag("lab-1"),
            &DropAt::Before("web-2".into()),
        )
        .unwrap();
        assert_eq!(
            names(&bm),
            [
                "web-1@PROD",
                "lab-1@PROD",
                "web-2@PROD",
                "db-1@PROD/db",
                "loose@-"
            ]
        );
    }

    #[test]
    fn a_bookmark_dropped_after_another_reorders_within_the_folder() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &drag("web-1"),
            &DropAt::After("web-2".into()),
        )
        .unwrap();
        assert_eq!(
            names(&bm),
            [
                "web-2@PROD",
                "web-1@PROD",
                "db-1@PROD/db",
                "lab-1@STAGING",
                "loose@-"
            ]
        );
    }

    #[test]
    fn a_reorder_that_changes_nothing_is_not_a_change() {
        let (mut bm, mut fo) = sample();
        let r = apply(
            &mut bm,
            &mut fo,
            &drag("web-1"),
            &DropAt::Before("web-2".into()),
        );
        assert_eq!(r, Ok(false));
    }

    #[test]
    fn a_bookmark_cannot_be_dropped_on_itself() {
        let (mut bm, mut fo) = sample();
        assert_eq!(
            apply(
                &mut bm,
                &mut fo,
                &drag("web-1"),
                &DropAt::After("web-1".into())
            ),
            Err(DropRefusal::OntoItself("web-1".into()))
        );
    }

    #[test]
    fn a_drop_on_a_folder_that_is_not_there_is_refused() {
        let (mut bm, mut fo) = sample();
        assert_eq!(
            apply(
                &mut bm,
                &mut fo,
                &drag("web-1"),
                &DropAt::Into(Some("NOPE".into()))
            ),
            Err(DropRefusal::NoSuchFolder("NOPE".into()))
        );
    }

    #[test]
    fn a_folder_goes_into_another_with_its_bookmarks_and_subfolders() {
        let (mut bm, mut fo) = sample();
        let r = apply(
            &mut bm,
            &mut fo,
            &[Dragged::Folder("PROD".into())],
            &DropAt::Into(Some("STAGING".into())),
        );
        assert_eq!(r, Ok(true));
        assert_eq!(
            names(&bm),
            [
                "web-1@STAGING/PROD",
                "web-2@STAGING/PROD",
                "db-1@STAGING/PROD/db",
                "lab-1@STAGING",
                "loose@-"
            ]
        );
    }

    #[test]
    fn a_folder_dropped_on_no_folder_becomes_a_root_folder() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &[Dragged::Folder("PROD/db".into())],
            &DropAt::Into(None),
        )
        .unwrap();
        assert_eq!(
            bm.iter()
                .find(|x| x.name == "db-1")
                .unwrap()
                .group
                .as_deref(),
            Some("db")
        );
    }

    #[test]
    fn a_folder_is_refused_into_itself_and_into_its_descendants() {
        let (mut bm, mut fo) = sample();
        for target in ["PROD", "PROD/db"] {
            assert_eq!(
                apply(
                    &mut bm,
                    &mut fo,
                    &[Dragged::Folder("PROD".into())],
                    &DropAt::Into(Some(target.into()))
                ),
                Err(DropRefusal::IntoItself {
                    folder: "PROD".into(),
                    target: target.into()
                })
            );
        }
        // Beside a bookmark of its own sub-folder is the same refusal.
        assert!(matches!(
            apply(
                &mut bm,
                &mut fo,
                &[Dragged::Folder("PROD".into())],
                &DropAt::After("db-1".into())
            ),
            Err(DropRefusal::IntoItself { .. })
        ));
    }

    #[test]
    fn a_folder_is_not_dropped_over_a_folder_of_the_same_name() {
        let (mut bm, mut fo) = sample();
        bm.push(b("old-db", "STAGING/db"));
        assert_eq!(
            apply(
                &mut bm,
                &mut fo,
                &[Dragged::Folder("PROD/db".into())],
                &DropAt::Into(Some("STAGING".into()))
            ),
            Err(DropRefusal::NameTaken("STAGING/db".into()))
        );
    }

    #[test]
    fn a_folder_dropped_beside_a_bookmark_goes_into_that_bookmarks_folder() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &[Dragged::Folder("EMPTY".into())],
            &DropAt::Before("lab-1".into()),
        )
        .unwrap();
        assert_eq!(fo[0].path, "STAGING/EMPTY");
    }

    #[test]
    fn a_folder_already_where_it_is_dropped_changes_nothing() {
        let (mut bm, mut fo) = sample();
        assert_eq!(
            apply(
                &mut bm,
                &mut fo,
                &[Dragged::Folder("PROD/db".into())],
                &DropAt::Into(Some("PROD".into()))
            ),
            Ok(false)
        );
    }

    #[test]
    fn several_dragged_bookmarks_keep_their_order() {
        let (mut bm, mut fo) = sample();
        let two = vec![
            Dragged::Bookmark("loose".into()),
            Dragged::Bookmark("lab-1".into()),
        ];
        apply(&mut bm, &mut fo, &two, &DropAt::Before("web-1".into())).unwrap();
        assert_eq!(&names(&bm)[..3], ["loose@PROD", "lab-1@PROD", "web-1@PROD"]);
        let (mut bm, mut fo) = sample();
        apply(&mut bm, &mut fo, &two, &DropAt::After("web-1".into())).unwrap();
        assert_eq!(&names(&bm)[..3], ["web-1@PROD", "loose@PROD", "lab-1@PROD"]);
    }

    fn fdrag(p: &str) -> Vec<Dragged> {
        vec![Dragged::Folder(p.to_string())]
    }

    #[test]
    fn a_folder_dropped_before_a_folder_takes_its_place() {
        let (mut bm, mut fo) = sample();
        assert_eq!(
            folder_children(&bm, &fo, None),
            ["PROD", "STAGING", "EMPTY"]
        );
        let changed = apply(
            &mut bm,
            &mut fo,
            &fdrag("STAGING"),
            &DropAt::BeforeFolder("PROD".into()),
        );
        assert_eq!(changed, Ok(true));
        assert_eq!(
            folder_children(&bm, &fo, None),
            ["STAGING", "PROD", "EMPTY"]
        );
        // The bookmarks are untouched; only the entries carry the order.
        assert_eq!(names(&bm), names(&sample().0));
    }

    #[test]
    fn a_sub_folder_dropped_after_a_root_folder_becomes_a_root() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &fdrag("PROD/db"),
            &DropAt::AfterFolder("STAGING".into()),
        )
        .unwrap();
        assert_eq!(
            folder_children(&bm, &fo, None),
            ["PROD", "STAGING", "db", "EMPTY"]
        );
        assert!(names(&bm).contains(&"db-1@db".to_string()));
    }

    #[test]
    fn a_folder_reorder_that_changes_nothing_writes_nothing() {
        let (mut bm, mut fo) = sample();
        let changed = apply(
            &mut bm,
            &mut fo,
            &fdrag("EMPTY"),
            &DropAt::AfterFolder("STAGING".into()),
        );
        assert_eq!(changed, Ok(false));
        let refused = apply(
            &mut bm,
            &mut fo,
            &fdrag("PROD"),
            &DropAt::BeforeFolder("PROD".into()),
        );
        assert_eq!(refused, Err(DropRefusal::OntoItself("PROD".into())));
        let refused = apply(
            &mut bm,
            &mut fo,
            &fdrag("PROD"),
            &DropAt::BeforeFolder("PROD/db".into()),
        );
        assert!(matches!(refused, Err(DropRefusal::IntoItself { .. })));
    }

    #[test]
    fn a_bookmark_dropped_beside_a_folder_goes_into_its_parent() {
        let (mut bm, mut fo) = sample();
        apply(
            &mut bm,
            &mut fo,
            &drag("loose"),
            &DropAt::BeforeFolder("PROD/db".into()),
        )
        .unwrap();
        assert!(names(&bm).contains(&"loose@PROD".to_string()));
    }

    #[test]
    fn nothing_dragged_is_refused() {
        let (mut bm, mut fo) = sample();
        assert_eq!(
            apply(&mut bm, &mut fo, &[], &DropAt::Into(None)),
            Err(DropRefusal::NothingDragged)
        );
    }

    #[test]
    fn check_drop_does_not_touch_its_input() {
        let (bm, fo) = sample();
        let copy = names(&bm);
        assert_eq!(
            check_drop(&bm, &fo, &drag("lab-1"), &DropAt::Into(None)),
            Ok(true)
        );
        assert_eq!(names(&bm), copy);
    }

    #[test]
    fn a_refused_drag_writes_nothing_and_an_accepted_one_survives_a_reload() {
        let d = tempfile::tempdir().unwrap();
        let store = BookmarkStore::with_settings(
            d.path().join("bookmarks.toml"),
            d.path().join("settings.toml"),
        );
        let (bm, _) = sample();
        for x in bm {
            store.upsert(x).unwrap();
        }
        let bytes = std::fs::read(&store.path).unwrap();
        let refused = store.move_items(
            &[Dragged::Folder("PROD".into())],
            &DropAt::Into(Some("PROD/db".into())),
        );
        assert!(refused.is_err());
        assert_eq!(
            std::fs::read(&store.path).unwrap(),
            bytes,
            "a refusal writes nothing"
        );
        let (all, changed) = store
            .move_items(&drag("lab-1"), &DropAt::Before("web-1".into()))
            .unwrap();
        assert!(changed);
        assert_eq!(names(&all)[0], "lab-1@PROD");
        assert_eq!(
            names(&store.load().unwrap())[0],
            "lab-1@PROD",
            "the file holds it"
        );
    }
}
