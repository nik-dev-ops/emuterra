//! The **file-level** structure of a `~/.ssh/config`: the groups a column-0
//! comment opens, and where each `Host` block sits among them.
//!
//! ## Two kinds of comment, two different homes
//!
//! An **indented** comment belongs to the host above it and is a hint — it becomes
//! `HostHints`, and `real_config.rs::hash_hints_from_comments_are_captured` pins
//! that. A **column-0** comment belongs to the file and is structure: `# PROD` over
//! twenty hosts means "group these twenty".
//!
//! The parser used to throw the second kind away, because `HostHints` is the only
//! place it had. This module is where the second kind lives instead, and
//! `HostBlock::group` is where it lands.
//!
//! ## The rule, and the measurement behind it
//!
//! A column-0 comment opens a group when its text is **shouted**: only uppercase
//! letters, digits, spaces, dashes, underscores and dots, 1–32 characters, with at
//! least one letter. `##` opens a subgroup one level deeper.
//!
//! Measured against all **eleven** column-0 comments in this machine's real config:
//! seven shouted headers in `~/.ssh/config.d/acme` (`# PROD`, `# STITCHING`, `#DEV`,
//! `#TEST`, `# INFRASTRUCTURE`, `## STORAGE`, `## NETWORK`) and four lowercase
//! prose comments in the other files. Seven admitted, four rejected.
//!
//! Case is not a guess. *"some prose about the server"* is 28 characters and would
//! have opened a group named after it. Case is the only feature of the eleven real
//! comments that separates a folder name from a sentence.
//!
//! **The known boundary.** `# Prod` in title case is **not** a group, so a user who
//! writes it gets ungrouped rows and no warning.

use std::fmt;

/// The longest label a group header may carry.
///
/// 32 is "a folder a person can read at a glance", not a number found by trying
/// values: the longest real header is `INFRASTRUCTURE` (14) and the longest real
/// comment is 84 characters of prose. Any cap between those two gives the same
/// answer on this machine's data, and the number is named here so a change to it
/// is a deliberate one.
const MAX_LABEL_CHARS: usize = 32;

/// Where a host sits in the file's structure, outermost group first.
///
/// `["INFRASTRUCTURE", "STORAGE"]` is a host under `## STORAGE` inside
/// `# INFRASTRUCTURE`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupPath(pub Vec<String>);

impl GroupPath {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The label this path ends with, which is the row a tree would select.
    pub fn leaf(&self) -> Option<&str> {
        self.0.last().map(String::as_str)
    }
}

impl fmt::Display for GroupPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(" / "))
    }
}

/// Whether a column-0 comment is a **shouted label**, and so opens a group.
///
/// Admitted: uppercase letters, digits, spaces, `-`, `_` and `.`; 1 to
/// [`MAX_LABEL_CHARS`] characters; at least one letter; nothing else at all.
///
/// Rejected, with the real examples that decide it: `"backup servers"` and
/// `"k3s nodes"` (lowercase), `"===="` (no letter), `"TODO: repair the staging
/// keys"` (a colon), and the long `legacy.example.com — CentOS
/// 5, OpenSSH 4.3 (legacy algorithms required)` (an em dash, a comma, lowercase).
pub fn is_group_header(text: &str) -> bool {
    // The empty string and a bare `##` are both "no label", and both are what a
    // user gets from a decorative rule line. They are not headers.
    let label = label_of(text);
    if label.is_empty() || label.len() > MAX_LABEL_CHARS {
        return false;
    }
    if !label.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    label
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, ' ' | '-' | '_' | '.'))
}

/// The depth a column-0 comment opens: `##` nests one level under the `#` above it.
pub fn header_depth(raw_comment: &str) -> u8 {
    if raw_comment.trim_start().starts_with("##") {
        2
    } else {
        1
    }
}

/// The text of a comment with its leading `#`s removed.
fn label_of(raw_comment: &str) -> &str {
    raw_comment.trim().trim_start_matches('#').trim()
}

/// Apply one column-0 comment to the path in force, returning the new path.
///
/// A `##` header replaces the innermost level rather than adding to it, so two
/// `##` siblings are siblings and not a chain:
///
/// ```text
/// # INFRASTRUCTURE      -> ["INFRASTRUCTURE"]
/// ## STORAGE            -> ["INFRASTRUCTURE", "STORAGE"]
/// ## NETWORK            -> ["INFRASTRUCTURE", "NETWORK"]   (not STORAGE)
/// ```
///
/// A `#` header **replaces** the path rather than adding to it, because two `#`
/// headers in one file are siblings: `# PROD` then `# STITCHING` puts the second
/// at depth 0, not inside the first. An earlier version pushed, and a real config
/// produced `["DEV", "TEST"]` for a host the user had grouped under `TEST`.
///
/// ```text
/// # DEV              -> ["DEV"]
/// Host k3s-1            (["DEV"])
/// # TEST             -> ["TEST"]
/// Host t1               (["TEST"])
/// ```
pub fn apply(path: &GroupPath, raw_comment: &str) -> GroupPath {
    let text = label_of(raw_comment);
    if !is_group_header(raw_comment) {
        return path.clone();
    }
    match header_depth(raw_comment) {
        1 => GroupPath(vec![text.to_string()]),
        _ => {
            let mut next = path.0.clone();
            if next.len() > 1 {
                next.pop();
            }
            next.push(text.to_string());
            GroupPath(next)
        }
    }
}
