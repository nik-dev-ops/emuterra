//! What the sidebar shows, and the one-time offer the change needs.
//!
//! ## The offer
//!
//! The sidebar used to list **every** host of `~/.ssh/config` — 38 of them under
//! `PROD` on the machine the decision was taken on. It now lists the **bookmarks**,
//! so a person with a full config opens to an empty sidebar.
//!
//! An empty sidebar with no explanation is a program that looks broken, so the
//! **first** launch after the change offers, once, in the bottom bar: *"Import
//! the N hosts the sidebar showed before?"* — and **N** is the number of hosts
//! the sidebar used to show, so the offer says what the person is losing.
//!
//! ## Why the offer is **once**
//!
//! Because a person who says "no" must not be asked again at every start, and a
//! person who says "yes" has nothing left to be told. The "have I already
//! offered" fact therefore lives in `settings.toml`
//! (`ui.sidebar_import_offered`), and the window writes it through
//! [`emuterra_session::Settings::update`] — the same locked read-set-write
//! `emt config set` does, so the CLI and the window cannot lose each
//! other's change.
//!
//! ## Why the note names the **menu**
//!
//! *"Sessions → Import"* is where the Import
//! **window** lives. The note names the menu now, and the menu row is **built** —
//! the words in the note are the words on the row.

use emuterra_session::hosts::SidebarSource;
use emuterra_session::Settings;
use std::path::Path;

/// The import offer's host-count sentences, selected by the catalogue's rule.
const IMPORT_OFFER_KEYS: [&str; 3] = [
    "sidebar.import-offer-one",
    "sidebar.import-offer-few",
    "sidebar.import-offer-many",
];

/// The localized import offer for a given number of hosts.
pub fn import_offer_text(hosts: usize) -> String {
    let count = hosts.to_string();
    emuterra_session::tr_counted!(IMPORT_OFFER_KEYS, hosts, "hosts" => &count)
}

/// The one-time offer, and the number it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOffer {
    /// How many hosts the sidebar used to show.
    pub hosts: usize,
    /// The sentence for the bottom bar.
    pub text: String,
}

/// The offer, if it is to be made.
///
/// `None` for every one of these, and each of them is a reason:
///
/// * the offer was already made (`ui.sidebar_import_offered`);
/// * the sidebar shows the config's hosts anyway (`ui.sidebar_source` is
///   `bookmarks+config`) — then there is nothing to import;
/// * the bookmark store is **not** empty — then the sidebar is not empty, and
///   the person has already chosen their hosts;
/// * the config has **no** host — then there is nothing to import either.
pub fn import_offer(
    settings: &Settings,
    ssh_config: &Path,
    bookmarks: &Path,
) -> Option<ImportOffer> {
    if settings.bool_or_default("ui.sidebar_import_offered") {
        return None;
    }
    if emuterra_session::hosts::source_from_settings(settings) != SidebarSource::Bookmarks {
        return None;
    }
    let candidates = emuterra_session::import::import_candidates(ssh_config, bookmarks);
    if candidates.is_empty() {
        return None;
    }
    // A person with bookmarks has already chosen their hosts: the sidebar is
    // not empty, and an offer to fill it would be noise.
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.to_path_buf(),
        ssh_config
            .parent()
            .unwrap_or(Path::new("."))
            .join("settings.toml"),
    );
    if store.load().map(|v| !v.is_empty()).unwrap_or(false) {
        return None;
    }
    let hosts = candidates.len();
    Some(ImportOffer {
        hosts,
        text: import_offer_text(hosts),
    })
}

/// The offer, and the mark that it was made.
///
/// The mark is written **after** the offer is decided and **before** it is
/// shown, so a crash between the two costs the person one repeated offer
/// rather than a silent change of their sidebar.
///
/// The write can fail — a `settings.toml` that exists and cannot be read is
/// refused by `Settings::update` on purpose — and the offer is then made
/// again at the next start, which is the right answer: the person was never
/// told.
pub fn offer_once(
    settings: &Settings,
    settings_path: &Path,
    ssh_config: &Path,
    bookmarks: &Path,
) -> Option<ImportOffer> {
    let offer = import_offer(settings, ssh_config, bookmarks)?;
    if let Err(e) = Settings::update(settings_path, "ui.sidebar_import_offered", "true") {
        eprintln!(
            "the offer to import the hosts could not be marked as made ({}): {e}; it \
             will be offered again at the next start",
            emuterra_session::display_path(settings_path)
        );
    }
    Some(offer)
}
