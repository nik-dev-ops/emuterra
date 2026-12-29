//! The **recursive remove** of a remote folder — what the window's *Delete*
//! does to a folder that is not empty.
//!
//! SFTP has no recursive remove: `RMDIR` refuses a folder that holds anything
//! (`SSH_FX_FAILURE`, which carries no reason). The walk is therefore the
//! client's, and its rules are the ones `rm -r` has:
//!
//! * a **link is removed, never followed** — the walk reads the entry's own
//!   kind from the listing (a listing is `lstat`-shaped), so a link to a
//!   folder is unlinked as a file;
//! * a **hidden** entry is an entry like any other;
//! * a refusal to remove one entry (a file a running process holds, a
//!   read-only folder) does **not** end the walk: it is recorded with its
//!   path and the step that failed, and the walk goes on;
//! * a folder whose contents could not all be removed is **kept**, and is
//!   not reported as a second failure: the failure that keeps it is listed;
//! * a refusal because the **folder** is read-only is retried **once**,
//!   after the folder's owner write bit is set (`chmod u+rwx`), the way
//!   `rm -rf` does for a folder it owns.
//!
//! The walk is written against [`RemoteFiles`], so it is the same walk for
//! the window, the command line and a test's in-memory server.

use super::{RemoteEntry, RemoteEntryKind, RemoteFiles, SftpFault};

/// How deep the walk goes. A tree deeper than this is refused at its
/// bottom and reported, so a server that fabricates folders cannot keep the
/// walk busy for ever.
const MAX_DEPTH: usize = 128;

/// How many times a listing that was **cut** is read again.
const MAX_PASSES: usize = 10_000;

/// The step an entry's removal stopped at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveStep {
    /// Reading the folder's entries.
    List,
    /// Removing the entry itself.
    Remove,
}

/// One entry that could not be removed, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveFailure {
    /// The path of the entry.
    pub path: String,
    /// The step that failed.
    pub step: RemoveStep,
    /// What the server (or the stream) said.
    pub fault: SftpFault,
}

impl RemoveFailure {
    /// The English sentence a log or a test reads; the window says the same
    /// fact through the catalogue.
    pub fn sentence(&self) -> String {
        let reason = self.fault.request_sentence();
        match self.step {
            RemoveStep::List => format!(
                "could not read \"{}\" to remove what is in it: {reason}",
                self.path
            ),
            RemoveStep::Remove => format!("could not remove \"{}\": {reason}", self.path),
        }
    }
}

/// What a recursive remove did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoveReport {
    /// How many entries (files, links and folders) were removed.
    pub removed: usize,
    /// Every entry that could not be removed, in the order the walk met them.
    pub failures: Vec<RemoveFailure>,
}

impl RemoveReport {
    /// Whether everything asked for is gone.
    pub fn is_complete(&self) -> bool {
        self.failures.is_empty()
    }
}

/// Why an original of a move is still there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveLeft {
    /// The entry was not copied.
    NotCopied(String),
    /// The file is not the one that was copied any more.
    Changed(String),
    /// The entry could not be read or removed.
    Failed(String, String),
}

/// What a move copied, by the path it was read from: the size and the
/// modification time (`0` when unknown).
pub type Copied = std::collections::BTreeMap<String, (u64, u64)>;

/// Removes the original of a move, only when all of it is in `copied` and
/// unchanged. Otherwise nothing is removed and the answer names what stands in
/// the way. A link is removed as a link, never its target.
pub fn remove_moved(
    files: &mut (impl RemoteFiles + ?Sized),
    path: &str,
    copied: &Copied,
) -> Vec<MoveLeft> {
    let (parent, name) = match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((parent, name)) => (parent, name),
        None => (".", path),
    };
    let entry = match files.list(parent) {
        Ok(listing) => listing.entries.into_iter().find(|entry| entry.name == name),
        Err(fault) => return vec![MoveLeft::Failed(path.to_string(), format!("{fault:?}"))],
    };
    let Some(entry) = entry else {
        return vec![MoveLeft::Failed(path.to_string(), "not found".to_string())];
    };
    let mut left = Vec::new();
    let mut plain = Vec::new();
    let mut folders = Vec::new();
    match entry.kind {
        RemoteEntryKind::Symlink => {
            let below = format!("{path}/");
            if copied.contains_key(path) || copied.keys().any(|key| key.starts_with(&below)) {
                plain.push(path.to_string());
            } else {
                left.push(MoveLeft::NotCopied(path.to_string()));
            }
        }
        RemoteEntryKind::Directory => {
            folders.push(path.to_string());
            let mut next = 0;
            while next < folders.len() {
                let folder = folders[next].clone();
                next += 1;
                let listing = match files.list(&folder) {
                    Ok(listing) if !listing.truncated => listing,
                    Ok(_) => {
                        left.push(MoveLeft::Failed(folder, "too many entries".to_string()));
                        continue;
                    }
                    Err(fault) => {
                        left.push(MoveLeft::Failed(folder, format!("{fault:?}")));
                        continue;
                    }
                };
                for child in listing.entries {
                    if child.name == "." || child.name == ".." {
                        continue;
                    }
                    let at = child_path(&folder, &child.name);
                    match child.kind {
                        RemoteEntryKind::Directory => folders.push(at),
                        RemoteEntryKind::File => check(at, &child, copied, &mut plain, &mut left),
                        _ => left.push(MoveLeft::NotCopied(at)),
                    }
                }
            }
        }
        _ => check(path.to_string(), &entry, copied, &mut plain, &mut left),
    }
    if !left.is_empty() {
        return left;
    }
    for file in plain {
        if let Err(fault) = files.remove(&file, false) {
            left.push(MoveLeft::Failed(file, format!("{fault:?}")));
        }
    }
    // The deepest first: a folder that gained an entry meanwhile stays.
    for folder in folders.into_iter().rev() {
        if let Err(fault) = files.remove(&folder, true) {
            left.push(MoveLeft::Failed(folder, format!("{fault:?}")));
        }
    }
    left
}

fn check(
    path: String,
    entry: &RemoteEntry,
    copied: &Copied,
    plain: &mut Vec<String>,
    left: &mut Vec<MoveLeft>,
) {
    match copied.get(&path) {
        None => left.push(MoveLeft::NotCopied(path)),
        Some((size, mtime)) => {
            let moved = entry.modified.and_then(|time| u64::try_from(time).ok());
            if entry.size != *size || (*mtime != 0 && moved.is_some_and(|now| now != *mtime)) {
                left.push(MoveLeft::Changed(path));
            } else {
                plain.push(path);
            }
        }
    }
}

/// Removes `path` — a file, a link, or a folder with everything in it.
///
/// `is_directory` is the kind the pane knows the entry by; a link to a folder
/// is **not** a directory here.
pub fn remove_tree(
    files: &mut (impl RemoteFiles + ?Sized),
    path: &str,
    is_directory: bool,
) -> RemoveReport {
    let mut report = RemoveReport::default();
    if !is_directory || empty_folder(files, path, 0, &mut report) {
        remove_one(files, path, is_directory, &mut report);
    }
    report
}

/// One `REMOVE` or `RMDIR`, counted or recorded.
fn remove_one(
    files: &mut (impl RemoteFiles + ?Sized),
    path: &str,
    is_directory: bool,
    report: &mut RemoveReport,
) -> bool {
    match files.remove(path, is_directory) {
        Ok(()) => {
            report.removed += 1;
            true
        }
        Err(fault) => {
            report.failures.push(RemoveFailure {
                path: path.to_string(),
                step: RemoveStep::Remove,
                fault,
            });
            false
        }
    }
}

/// Whether the refusal is the kind a read-only folder gives.
fn is_permission_refusal(fault: &SftpFault) -> bool {
    matches!(fault, SftpFault::Refused(detail) if detail.contains("PERMISSION_DENIED"))
}

/// The path of a child. `.` is the server's home and a child of it is
/// `./name`; the root is `/`.
fn child_path(folder: &str, name: &str) -> String {
    if folder.ends_with('/') {
        format!("{folder}{name}")
    } else {
        format!("{folder}/{name}")
    }
}

/// Removes the entry `child` of `parent`; a permission refusal is retried
/// once after `parent` is made writable.
fn remove_in(
    files: &mut (impl RemoteFiles + ?Sized),
    parent: &str,
    child: &str,
    is_directory: bool,
    made_writable: &mut bool,
    report: &mut RemoveReport,
) -> bool {
    let mut tried = files.remove(child, is_directory);
    if let Err(fault) = &tried {
        if is_permission_refusal(fault) && !*made_writable {
            *made_writable = true;
            if files.set_permissions(parent, 0o700).is_ok() {
                tried = files.remove(child, is_directory);
            }
        }
    }
    match tried {
        Ok(()) => {
            report.removed += 1;
            true
        }
        Err(fault) => {
            report.failures.push(RemoveFailure {
                path: child.to_string(),
                step: RemoveStep::Remove,
                fault,
            });
            false
        }
    }
}

/// Removes everything **inside** a folder. `true` when the folder is empty.
fn empty_folder(
    files: &mut (impl RemoteFiles + ?Sized),
    path: &str,
    depth: usize,
    report: &mut RemoveReport,
) -> bool {
    if depth >= MAX_DEPTH {
        report.failures.push(RemoveFailure {
            path: path.to_string(),
            step: RemoveStep::List,
            fault: SftpFault::Other(format!(
                "the folder is nested deeper than {MAX_DEPTH} levels"
            )),
        });
        return false;
    }
    let mut clean = true;
    let mut made_writable = false;
    for _ in 0..MAX_PASSES {
        let listing = match files.list(path) {
            Ok(listing) => listing,
            Err(fault) => {
                report.failures.push(RemoveFailure {
                    path: path.to_string(),
                    step: RemoveStep::List,
                    fault,
                });
                return false;
            }
        };
        let mut progress = 0usize;
        let mut stuck = 0usize;
        for entry in &listing.entries {
            if entry.name == "." || entry.name == ".." {
                continue;
            }
            let child = child_path(path, &entry.name);
            let is_folder = entry.kind == RemoteEntryKind::Directory;
            let gone = (!is_folder || empty_folder(files, &child, depth + 1, report))
                && remove_in(files, path, &child, is_folder, &mut made_writable, report);
            if gone {
                progress += 1;
            } else {
                stuck += 1;
                clean = false;
            }
        }
        if !listing.truncated {
            break;
        }
        // A cut listing is read again for what is left; when nothing could be
        // removed the same batch would come back for ever, so the walk stops
        // and what is left is the report's failures.
        if progress == 0 {
            if stuck == 0 {
                break;
            }
            return false;
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sftp::{DirectoryLister, RemoteEntry, RemoteListing};
    use std::collections::{BTreeMap, BTreeSet};

    /// An in-memory server: a map of path to kind, with refusals on demand.
    #[derive(Default)]
    struct Memory {
        tree: BTreeMap<String, RemoteEntryKind>,
        refuse: BTreeSet<String>,
        read_only: BTreeSet<String>,
        unreadable: BTreeSet<String>,
        chmods: Vec<String>,
        listed: Vec<String>,
    }

    impl Memory {
        fn with(paths: &[(&str, RemoteEntryKind)]) -> Self {
            let mut memory = Memory::default();
            for (path, kind) in paths {
                memory.tree.insert((*path).to_string(), *kind);
            }
            memory
        }
        fn children(&self, folder: &str) -> Vec<(String, RemoteEntryKind)> {
            let prefix = format!("{}/", folder.trim_end_matches('/'));
            self.tree
                .iter()
                .filter(|(path, _)| {
                    path.strip_prefix(&prefix)
                        .is_some_and(|rest| !rest.contains('/'))
                })
                .map(|(path, kind)| (path[prefix.len()..].to_string(), *kind))
                .collect()
        }
    }

    fn entry(name: &str, kind: RemoteEntryKind) -> RemoteEntry {
        RemoteEntry {
            name: name.to_string(),
            kind,
            size: 0,
            modified: None,
            uid: None,
            gid: None,
            permissions: None,
            target: None,
        }
    }

    impl DirectoryLister for Memory {
        fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
            self.listed.push(path.to_string());
            if self.unreadable.contains(path) {
                return Err(SftpFault::Refused(
                    "SSH_FX_PERMISSION_DENIED (3): Permission denied".to_string(),
                ));
            }
            let mut entries = vec![
                entry(".", RemoteEntryKind::Directory),
                entry("..", RemoteEntryKind::Directory),
            ];
            entries.extend(
                self.children(path)
                    .into_iter()
                    .map(|(name, kind)| entry(&name, kind)),
            );
            Ok(RemoteListing {
                entries,
                truncated: false,
            })
        }
    }

    impl RemoteFiles for Memory {
        fn mkdir(&mut self, _: &str) -> Result<(), SftpFault> {
            Ok(())
        }
        fn rename(&mut self, _: &str, _: &str) -> Result<(), SftpFault> {
            Ok(())
        }
        fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault> {
            let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
            if self.read_only.contains(parent) {
                return Err(SftpFault::Refused(
                    "SSH_FX_PERMISSION_DENIED (3): Permission denied".to_string(),
                ));
            }
            if self.refuse.contains(path) {
                return Err(SftpFault::Refused(
                    "SSH_FX_FAILURE (4): Failure".to_string(),
                ));
            }
            if is_directory && !self.children(path).is_empty() {
                return Err(SftpFault::Refused(
                    "SSH_FX_FAILURE (4): Failure".to_string(),
                ));
            }
            self.tree.remove(path);
            Ok(())
        }
        fn set_permissions(&mut self, path: &str, _: u32) -> Result<(), SftpFault> {
            self.chmods.push(path.to_string());
            self.read_only.remove(path);
            Ok(())
        }
        fn stat(&mut self, _: &str) -> Result<RemoteEntry, SftpFault> {
            Err(SftpFault::Other("not used".to_string()))
        }
    }

    use RemoteEntryKind::{Directory as D, File as F, Symlink as L};

    #[test]
    fn a_folder_with_hidden_children_goes_with_everything_in_it() {
        let mut server = Memory::with(&[
            ("./docker", D),
            ("./docker/play", D),
            ("./docker/play/.cachedata", D),
            ("./docker/play/.cachedata/index.db", F),
            ("./docker/play/.cachedata/index.db-wal", F),
            ("./docker/play/a.txt", F),
        ]);
        let report = remove_tree(&mut server, "./docker/play", true);
        assert!(report.is_complete(), "{:?}", report.failures);
        assert_eq!(report.removed, 5);
        assert_eq!(server.tree.keys().collect::<Vec<_>>(), ["./docker"]);
    }

    #[test]
    fn a_link_to_a_folder_is_removed_and_never_followed() {
        let mut server = Memory::with(&[
            ("./t", D),
            ("./t/link", L),
            ("./outside", D),
            ("./outside/keep.txt", F),
        ]);
        let report = remove_tree(&mut server, "./t", true);
        assert!(report.is_complete());
        assert!(!server.listed.iter().any(|path| path.contains("link")));
        assert!(server.tree.contains_key("./outside/keep.txt"));
    }

    #[test]
    fn one_refused_child_is_named_and_the_walk_goes_on() {
        let mut server = Memory::with(&[
            ("./d", D),
            ("./d/busy.db", F),
            ("./d/a", F),
            ("./d/sub", D),
            ("./d/sub/b", F),
        ]);
        server.refuse.insert("./d/busy.db".to_string());
        let report = remove_tree(&mut server, "./d", true);
        assert_eq!(report.removed, 3, "a, sub/b and sub");
        assert_eq!(report.failures.len(), 1, "the kept folder is not a failure");
        let failure = &report.failures[0];
        assert_eq!(failure.path, "./d/busy.db");
        assert_eq!(failure.step, RemoveStep::Remove);
        let sentence = failure.sentence();
        assert!(
            sentence.contains("could not remove \"./d/busy.db\""),
            "{sentence}"
        );
        assert!(!sentence.contains("listing"), "{sentence}");
        assert!(server.tree.contains_key("./d"), "the folder is kept");
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_a_list_failure() {
        let mut server = Memory::with(&[("./d", D), ("./d/x", D), ("./d/y", F)]);
        server.unreadable.insert("./d/x".to_string());
        let report = remove_tree(&mut server, "./d", true);
        assert_eq!(report.removed, 1, "y");
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].step, RemoveStep::List);
        assert!(report.failures[0].sentence().contains("could not read"));
    }

    #[test]
    fn a_read_only_folder_is_made_writable_once_and_emptied() {
        let mut server =
            Memory::with(&[("./d", D), ("./d/ro", D), ("./d/ro/a", F), ("./d/ro/b", F)]);
        server.read_only.insert("./d/ro".to_string());
        let report = remove_tree(&mut server, "./d", true);
        assert!(report.is_complete(), "{:?}", report.failures);
        assert_eq!(server.chmods, ["./d/ro"], "one chmod for the folder");
        assert!(server.tree.is_empty());
    }

    #[test]
    fn a_single_file_is_removed_without_a_listing() {
        let mut server = Memory::with(&[("./f", F)]);
        let report = remove_tree(&mut server, "./f", false);
        assert_eq!(report.removed, 1);
        assert!(server.listed.is_empty());
    }

    #[test]
    fn a_refusal_of_a_remove_never_says_listing() {
        let fault = SftpFault::Refused("SSH_FX_FAILURE (4): Failure".to_string());
        assert_eq!(
            fault.request_sentence(),
            "the server refused the request: SSH_FX_FAILURE (4): Failure"
        );
    }

    fn copied(files: &[&str]) -> Copied {
        files
            .iter()
            .map(|path| (path.to_string(), (0, 0)))
            .collect()
    }

    #[test]
    fn a_moved_folder_stays_whole_when_an_entry_was_not_copied() {
        use RemoteEntryKind::{Directory, File, Symlink};
        let mut server = Memory::with(&[
            ("/top", Directory),
            ("/top/a", File),
            ("/top/link", Symlink),
        ]);
        let left = remove_moved(&mut server, "/top", &copied(&["/top/a"]));
        assert_eq!(left, [MoveLeft::NotCopied("/top/link".to_string())]);
        assert!(server.tree.contains_key("/top/a"), "nothing was removed");

        server.tree.remove("/top/link");
        let other_size = [("/top/a".to_string(), (7, 0))].into_iter().collect();
        let left = remove_moved(&mut server, "/top", &other_size);
        assert_eq!(left, [MoveLeft::Changed("/top/a".to_string())]);

        assert!(remove_moved(&mut server, "/top", &copied(&["/top/a"])).is_empty());
        assert!(server.tree.is_empty());
    }

    #[test]
    fn a_moved_link_goes_as_a_link() {
        use RemoteEntryKind::{Directory, File, Symlink};
        let mut server =
            Memory::with(&[("/top", Directory), ("/top/link", Symlink), ("/kept", File)]);
        let left = remove_moved(&mut server, "/top/link", &copied(&["/top/link/a"]));
        assert!(left.is_empty(), "{left:?}");
        assert!(!server.tree.contains_key("/top/link"));
        assert!(server.tree.contains_key("/kept"));
    }
}
