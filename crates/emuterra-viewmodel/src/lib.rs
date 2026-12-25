//! `emuterra-viewmodel` — the window-independent view models of Emuterra.
//!
//! ## Why this crate exists
//!
//! It holds the **logic that is not drawing**, outside `emuterra-ui`:
//!
//! * [`file_pane`] — the browser's virtualised list: entries, columns, sort, filter, selection, the
//!   hidden toggle and the scroll.
//! * [`queue`] — the transfer queue's rows, aggregate and planned rows, and the two settings-driven
//!   rules beside them.
//! * [`remote_keys`] — the server-keys dialog: rows, badges, selection, the
//!   add form's validation, the removal confirmation and the folder table.
//! * [`tree`] — the session tree: the flat row list, the grouping rule and the collapse view.
//! * [`status`] — the counted sentences: the tables of catalogue keys and the one selector that
//!   picks the plural row.
//! * [`icons`] — the icon **use** ([`icons::IconId`]): the name the code asks
//!   for. Which file answers it is the window's own manifest.
//! * [`icon_map`] — the **command table**: which icon every command of the
//!   window draws, on every surface it is drawn on.
//!
//! ## What may live here
//!
//! Logic and text keys only. No drawing, no windowing, no I/O against a host.
//! The dependencies are the same GUI-free crates the command line uses —
//! `emuterra-session` (the schema, the catalogue, the bookmarks) and
//! `emuterra-transfer` (the engine's own `TaskView`) — and that is the whole
//! closure test: `cargo tree -p emuterra-viewmodel` must show no `emuterra-ui`,
//! `emuterra-termgpu` or `winit`/`wgpu`.
//!
//! The current window depends on this crate and re-exports it
//! (`emuterra_ui::file_pane`, `emuterra_ui::transfer_queue`,
//! `emuterra_ui::chrome::tree`, `emuterra_ui::app::counted_key`), so no path
//! in the window or its tests changes — the gate of step 1 is that the
//! window's own model tests stay green **unmodified**.

pub mod file_pane;
pub mod icon_map;
pub mod icons;
pub mod paths;
pub mod queue;
pub mod remote_keys;
pub mod status;
pub mod tree;
pub mod url_open;
