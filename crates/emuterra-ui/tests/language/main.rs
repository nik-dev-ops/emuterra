//! The **language** group: the tests that swap the process-wide translator.
//!
//! ## What belongs here
//!
//! A module belongs here when it **installs** a catalogue — `i18n::install` —
//! and reads sentences through it. The installed translator is one
//! process-wide value, so such a module cannot share a process with a module
//! that only *reads* the shipped catalogue: the reader measures a panel whose
//! width is the text's width, or walks a mnemonic letter that the other
//! language spells differently, and it fails while the swap is up. Which
//! reader fails is the thread schedule's choice.
//!
//! ## What makes a swap safe
//!
//! Not the one-thread flag. Every test of this binary takes the process-wide
//! lock of `support/language.rs` before it reads or writes the translator and
//! holds it until the test returns, so the tests of this group are mutually
//! exclusive where the catalogue is concerned and a walk at any thread count
//! is green. A test that installs puts the previous catalogue back through the
//! guard's `Drop`, so a panic cannot leak the foreign catalogue into the next
//! test.
//!
//! A module that needs only a dedicated *schedule* — a local shell or a timing
//! bound, with no catalogue swap — belongs to `serial`.

#[path = "../support/language.rs"]
mod language;

// The **visual sweep's guard**: every dialog of the inventory, in both
// catalogues, at a small window and a roomy one, at 100 % and at 150 % —
// no scroll, no overflow, no overlap. A module that installs a catalogue
// lives here.
#[path = "dialog_sweep.rs"]
mod dialog_sweep;

// The server keys table window is wide enough for its columns, in both catalogues.
#[path = "dialog_table_width.rs"]
mod dialog_table_width;

// The one readiness wait in this group turns on application cursor mode with
// `printf` in the local shell, which is a Unix-only test.
#[cfg(unix)]
#[path = "../support/shell_ready.rs"]
mod shell_ready;

#[path = "fallback_note.rs"]
mod fallback_note;
// The rotation dialog's default target in both catalogues: it swaps the
// process-wide catalogue, so it lives here and holds the lock.
#[path = "../export_summary_sr.rs"]
mod export_summary_sr;
#[path = "../macro_steps_reachability.rs"]
mod macro_steps_reachability;
#[path = "rotation_default_target.rs"]
mod rotation_default_target;
#[path = "../setting_labels.rs"]
mod setting_labels;

/// The host-finding surfaces, painted offscreen in both catalogues.
#[path = "host_finding.rs"]
mod host_finding;
#[path = "sheet_narrow.rs"]
mod sheet_narrow;
// The Edit session window is as tall as its tallest section, in both catalogues.
#[path = "edit_session_window.rs"]
mod edit_session_window;
// The search strip's offscreen pictures, in both themes and both
// catalogues. A module that installs a catalogue lives here.
#[path = "search_strip_pictures.rs"]
mod search_strip_pictures;

/// The changed-host-key panel's Serbian shape: the collapsed body fits the
/// 1169×635 window with no scroll note, in the language whose sentences are the
/// longer ones.
#[path = "hostkey_fits.rs"]
mod hostkey_fits;

/// The **status details** — the strip's summary and the panel with the whole
/// text, painted offscreen in both catalogues. A module that installs a
/// catalogue lives here.
#[path = "status_details_pictures.rs"]
mod status_details_pictures;

// The **risky dialogs** and the popup rules of the window: no menu
// marker in a Serbian dialog, Cancel first and the primary last, and no scroll at
// a small window.
#[path = "dialog_parity.rs"]
mod dialog_parity;

// The split panes' identity headers, painted offscreen in both themes, both
// catalogues and both window sizes. A module that installs a catalogue lives
// here.
#[path = "pane_identity_pictures.rs"]
mod pane_identity_pictures;

// The remote path with the host's **alias** in front of it, painted offscreen
// in both catalogues. A module that installs a catalogue lives here.
#[path = "remote_alias_pictures.rs"]
mod remote_alias_pictures;

// The sidebar's transfer panel in both catalogues at every sidebar width: no
// cut number or word, no label or target past an edge.
#[path = "../sidebar_transfers.rs"]
mod sidebar_transfers;
