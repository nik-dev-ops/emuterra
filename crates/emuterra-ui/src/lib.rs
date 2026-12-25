//! `emuterra-ui` — the window: the winit event loop, DPI, and the theme that
//! frames the terminal.
//!
//! The crate that knows about winit, and nothing else: the GPU side is
//! `emuterra-termgpu`, the grid is `emuterra-termcore`. This crate's whole job
//! is to own the surface, turn events into frames, and get out of the way.
//!
//! ## Why there is a headless helper
//!
//! That is a claim about **process resources**, not about pixels, so
//! [`open_close_cycles`] opens and closes windows without entering a blocking
//! loop: a test can call it ten times and count the file descriptors before and
//! after. A test that entered the real loop would need a person to close the
//! window, and a test that never opened one would prove nothing about leaks.
//!
//! ## One event loop, many windows
//!
//! winit allows exactly one event loop per process, so [`open_close_cycles`]
//! builds **one** loop and cycles windows on it. That is also what leaks: the
//! per-window resources are the window, the surface and the device — not the
//! loop.

use std::fmt;

use emuterra_termgpu::metrics::RenderMetrics;

pub mod a11y;
pub mod agent_forward_dialog;
pub mod ai_audit;
pub mod ai_confirm;
pub mod ai_palette;
pub mod ai_panel;
pub mod ai_request;
pub mod app;
pub mod app_icon;
pub mod badge_tooltip;
pub mod breadcrumb;
pub mod build_info;
pub mod capture;
pub mod capture_dpi;
pub mod chrome;
pub mod clipboard;
pub mod clock;
pub mod command_palette;
pub mod commands_page;
pub mod config_notes;
pub mod conflict_dialog;
pub mod connect;
pub mod connect_dialog;
pub mod context_menu;
pub mod control_width;
pub mod copy_mode;
pub mod crash_panel;
pub mod cursor;
pub mod design;
pub mod diagnostics_page;
pub mod dialog_link;
pub mod dialog_platform;
#[cfg(all(windows, feature = "test-hooks"))]
pub mod dialog_test_hook;
pub mod dialog_window;
pub mod diff_view;
pub mod driver_text;
pub mod drop_point;
pub mod drop_upload;
pub mod drop_worker;
pub mod edit_worker;
pub mod empty_states;
pub mod export_dialog;
pub mod field;
pub mod file_dialog;
pub mod file_ops_dialog;
pub mod file_pane;
pub mod file_state;
pub mod folder_key_dialog;
pub mod fonts;
pub mod form_page;
pub mod geometry;
pub mod help;
pub mod help_page;
pub mod high_contrast;
pub mod host_details_dialog;
pub mod host_finding;
pub mod host_groups;
pub mod host_key_dialog;
pub mod host_picker;
pub mod hosts_page;
pub mod icons;
pub mod image_actions;
pub mod images;
pub mod import_dialog;
pub mod instrument;
pub mod ipc_server;
pub mod kbdint_dialog;
pub mod key_batch_dialog;
pub mod keybindings_page;
pub mod keygen_dialog;
pub mod layout;
pub mod local_files;
pub mod look;
pub mod transfer_confirm;
pub mod type_ahead;
pub mod macro_playback {
    pub use emuterra_macro::*;
}
pub mod macro_recorder;
pub mod macro_steps;
pub mod mcp_activity;
pub mod mcp_host;
pub mod mem_trim;
pub mod menu_bar;
pub mod modal;
pub mod modal_position;
pub mod motion;
pub mod mouse;
pub mod notice;
pub mod onboarding;
pub mod osc52;
pub mod pane_tree;
pub mod parallel_dialog;
pub mod parallel_panel;
pub mod passphrase_dialog;
pub mod password_dialog;
pub mod paste_dialog;
pub mod path_box;
pub mod path_field;
pub mod pending;
pub mod preset_dialog;
pub mod prompt;
pub mod prompt_watch;
pub mod queue_worker;
pub mod reconnect;
pub mod remote_keys_dialog;
pub mod rotate_dialog;
pub mod scroll_sync;
pub mod secret_dialog;
pub mod serial_transport;
pub mod session;
pub mod session_sheet;
pub mod setting_labels;
pub mod settings_page;
pub mod settings_preview;
pub mod sftp_pane;
pub mod sftp_worker;
pub mod shell_integration_dialog;
pub mod sidebar;
pub mod sidebar_columns;
pub mod sidebar_filter;
pub mod software;
pub mod split;
pub mod splitter;
pub mod status_details;
pub mod sudo_dialog;
pub mod sync_dialog;
pub mod syntax;
pub mod syntax_editor;
pub mod tabs;
pub mod theme;
pub mod tile_view;
pub mod transfer_queue;
pub mod transport;
pub mod tree_drag;
pub mod tree_menu;
pub mod tunnel_form;
pub mod tunnel_panel;
pub mod type_scale;
pub mod typed_ssh_offer;
pub mod update_panel;
pub mod update_schedule;
pub mod urls;
pub mod vault_dialog;
pub mod vault_unlock;
pub mod widgets;
pub mod window;
pub mod windows;

pub use app::TerminalApp;
pub use window::Window;

/// Everything that can stop the window from opening or from running.
#[derive(Debug)]
pub enum UiError {
    /// winit (or the surface) refused to build the event loop or window.
    EventLoop(String),
    /// The GPU side failed; see `emuterra_termgpu::device::GpuError`.
    Gpu(emuterra_termgpu::device::GpuError),
}

impl fmt::Display for UiError {
    // Prints a plain-English reason for the start-up failure.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiError::EventLoop(m) => write!(f, "the event loop could not start: {m}"),
            UiError::Gpu(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for UiError {}

/// Why the window could not be built.
#[derive(Debug)]
pub enum WindowError {
    EventLoop(String),
    Gpu(emuterra_termgpu::device::GpuError),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WindowError::EventLoop(m) => write!(f, "{m}"),
            WindowError::Gpu(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WindowError {}

/// Open and close `times` windows on `event_loop`, without entering the
/// blocking loop.
///
/// It runs the **real** `ApplicationHandler` loop and, inside it, opens and
/// closes `times` windows: each `CloseRequested` drops the current window
/// (surface before device) and opens the next, and the loop exits after the
/// last. That path is the one a person exercises, and it is the one that must
/// not leak.
///
/// The event loop is created here (not passed in) because a window may only be
/// created from a **running** loop's `ActiveEventLoop`, and winit allows
/// exactly one loop per process — so a test drives this function, and the
/// function owns the loop.
pub fn open_close_cycles(times: usize) -> Result<(), UiError> {
    window::run_cycling(times, "emuterra", bundled_faces(), empty_grid(), |_| {})
}

/// Like [`open_close_cycles`], but calls `after_each_window` once per closed
/// window so a caller can sample something per cycle (a test counts its file
/// descriptors). The callback runs inside the event loop, after the window has
/// been dropped, which is exactly the point at which a leaked handle would be
/// visible.
pub fn open_close_cycles_with(
    times: usize,
    after_each_window: impl Fn(usize) + 'static,
) -> Result<(), UiError> {
    window::run_cycling(
        times,
        "emuterra",
        bundled_faces(),
        empty_grid(),
        after_each_window,
    )
}

/// Keep one window open, drawing `frames` frames, then close it.
///
/// The callback receives `(frame_index, your_own_count)` after each frame, so a
/// caller can sample whatever it measures. One window for the whole run,
/// because this environment (WSLg + Wayland) tolerates only one window per
/// event loop; see the test's module comment and winit#4306.
pub fn with_a_window_for_frames(
    metrics: RenderMetrics,
    title: &str,
    faces: emuterra_termgpu::Faces,
    grid: emuterra_termcore::Grid,
    on_frame: &mut dyn FnMut(usize, usize),
) -> Result<(), UiError> {
    window::run_for_frames(metrics, title, faces, grid, on_frame)
}

/// Run the window until the person closes it, rendering `grid`.
///
/// This is what a person sees of it.
pub fn run_with_grid(
    metrics: RenderMetrics,
    title: &str,
    grid: &emuterra_termcore::Grid,
) -> Result<(), UiError> {
    let mut owned = emuterra_termcore::Grid::new(grid.cols(), grid.rows());
    for r in 0..grid.rows() {
        for c in grid.row_text(r).chars() {
            owned.print(c);
        }
    }
    Window::run(metrics, title, bundled_faces(), owned)
}

/// Run the window, optionally proving that something was drawn on it.
///
/// With `verify_frames = Some(n)`, `n` frames are drawn, the **swapchain** is
/// read back, and the number of pixels that are not the background is returned;
/// the window then closes by itself. That is the difference between "a window
/// opened" and "something is on the screen", and it is the only claim available
/// in an environment with no screenshot tool.
pub fn run_with_grid_verified(
    backend: window::DisplayBackend,
    metrics: RenderMetrics,
    title: &str,
    grid: &emuterra_termcore::Grid,
    max_fps: u16,
    verify_frames: Option<u32>,
) -> Result<Option<window::FrameProof>, UiError> {
    // `Window::run_with` owns the event loop. Building one here as well would
    // make winit refuse the second one ("EventLoop can't be recreated") — a
    // misleading error for a duplicated call rather than a real environment
    // problem.
    Window::run_with(
        backend,
        metrics,
        title,
        bundled_faces(),
        grid_to_owned(grid),
        max_fps,
        verify_frames,
    )
}

/// Copy a grid, because the event loop needs to own it for `'static`.
fn grid_to_owned(grid: &emuterra_termcore::Grid) -> emuterra_termcore::Grid {
    let mut owned = emuterra_termcore::Grid::new(grid.cols(), grid.rows());
    for r in 0..grid.rows() {
        for c in grid.row_text(r).chars() {
            owned.print(c);
        }
    }
    owned
}

/// An empty grid, for the leak helper (it measures resources, not content).
fn empty_grid() -> emuterra_termcore::Grid {
    emuterra_termcore::Grid::new(80, 24)
}

/// The **test** faces, loaded once.
///
/// `mono-test.ttf`, in all four slots, with no real bold: these helpers drive the
/// leak and measurement tests and the examples, all of which are written against
/// that font's glyph ids. `include_bytes!` rather than `std::fs::read` of a
/// `CARGO_MANIFEST_DIR` path, because reading the source tree at run time is the
/// defect `tests/fonts.rs` pins in `main.rs` and there is no reason for it to
/// survive here: the bytes are identical and one is compiled in.
fn bundled_faces() -> emuterra_termgpu::Faces {
    let bytes: &[u8] = include_bytes!("../../../assets/fonts/mono-test.ttf");
    let font = emuterra_termgpu::atlas::load_font(bytes).expect("the test font loads");
    emuterra_termgpu::Faces::single(font)
}
