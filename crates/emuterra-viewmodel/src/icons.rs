//! The icon **vocabulary** — the name the code asks for, never a file.
//!
//! The window resolves an [`IconId`] through its own Fluent manifest
//! (`assets/icons/MANIFEST.toml` + resvg). The type is in the view model
//! because the **session tree rows** name icons.

/// A **use** — what the code asks for — never a file name.
///
/// `IconId("packages")`, not `IconId("ic_fluent_box_24_filled.svg")`: the file may be
/// replaced by another vendor's tomorrow and no call site may notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IconId(pub &'static str);

impl std::fmt::Display for IconId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
