//! The file pane's model **lives in `emuterra-viewmodel`**.
//!
//! This module is the window's old path: the model moved verbatim so the
//! window and its tests read one source.
//! What stays here is the window's own glue: the emptiness rule is the
//! model's (`FilePane::listing_is_empty`), the sentence of an empty listing
//! is the table's ([`crate::empty_states`]), and the one place that joins
//! them is this file — which is what `tests/empty_states.rs` checks.

pub use emuterra_viewmodel::file_pane::*;

/// **What this listing says when it has nothing in it** — the table's row for
/// `list`, or `None` when the listing has rows.
///
/// One rule for both browsers: the SFTP side tab and the Files tab's remote
/// pane are two views over one listing, and an emptiness test written in
/// either of them would be a second answer to "is this list empty". The
/// model gives the test ([`FilePane::listing_is_empty`]); the table gives the
/// sentence; this function is the one join.
pub fn empty_state(
    pane: &FilePane,
    list: crate::empty_states::ListId,
) -> Option<crate::chrome::EmptyState> {
    pane.listing_is_empty()
        .then(|| crate::empty_states::empty_state(list))
}
