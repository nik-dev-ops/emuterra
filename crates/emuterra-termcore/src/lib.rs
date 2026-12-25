//! ## What this crate is
//!
//! `vte` knows what `CSI 2 J` means; it knows nothing about what a window is,
//! where the cursor is, or how much text fits in a row. This crate is that
//! other half, and has **no** GUI dependency at all: no windows, GPU, images,
//! fonts or async runtime (`tests/no_gui_dependencies.rs` proves that by reading
//! the real manifest). That is the condition under which a future
//! `emuterra-core` can be windowless and `emuterra-cli` can use the same terminal
//! emulation code.
//!
//! ## The two places that touch the file system
//!
//! The crate has no network, window or runtime, but it does touch the disk in
//! exactly **two** named places, and `tests/io_boundary.rs` fails if a third
//! appears:
//!
//! 1. `scrollback.rs` — the **scrollback spill file**: one `0600` file per
//!    session, removed on `Drop`, and leftovers of dead sessions are swept at
//!    the next start (`sweep_stale_spills`). Its unit tests use a temporary
//!    directory; `spill_dir = None` keeps everything in memory.
//! 2. `syntax/custom.rs` — the **user's syntax-highlight definitions**, read
//!    once from a path the caller names.
//!
//! ## Three things most often done wrongly
//!
//! 1. **`vte` does not need our UTF-8 state machine.** `vte::Parser::advance_partial_utf8`
//!    **already does** that and keeps a partial character between calls. Our extra layer would be a
//!    second place where UTF-8 can break, with no benefit at all.
//! 2. **Deferred wrap.** A character written in the last column does **not**
//!    move the cursor and does **not** scroll; it only sets the state "wrap is
//!    mandatory", and the next character performs it. A terminal that scrolls
//!    immediately looks correct right up to the moment a row reaches the last
//!    column — and then the content shifts by one row too late, once for every
//!    row at the bottom of the screen.
//! 3. **Character width is not cell width.** CJK and emoji occupy two cells of
//!    which the second is marked as a continuation; combining marks and ZWJ have
//!    width 0 and belong to the preceding cell. Computing "one character = one
//!    cell" gives precisely a symmetric shift of every line containing Cyrillic
//!    or an emoji.
//!
//! ## Division of labour with the rest of the project
//!
//! | Here | Elsewhere |
//! |------|--------|
//! | `print`/`execute`/`CSI`, grid, widths, scrollback, reflow mechanics | window and renderer, selection, search, OSC/DCS semantics, images |
//!
//! Reflow is **mechanics here, layout elsewhere**: see `Grid::resize`.
#![forbid(unsafe_code)]

mod attrs;
mod cell;
mod color;
pub mod cwd;
mod damage;
mod golden;
mod grid;
pub mod html;
pub mod hyperlink;
mod image;
mod keys;
mod modes;
mod mouse;
pub mod osc52;
pub mod palette;
mod parser;
pub mod paste;
mod scrollback;
pub mod search;
// The selection model's `Point` is **not** re-exported at the crate root:
// the root's `Point` is the search engine's, and the two are different types
// (the selection's names its line by its stable id, the search's by its
// index). Until then they live apart on purpose.
pub mod selection;
mod snapshot;
pub mod syntax;
pub mod url;
pub mod visible;

pub use attrs::{CellAttrs, Underline};
pub use cell::{Cell, CellWidth};
pub use color::{Color, Rgb};
pub use cwd::{Cwd, MAX_CWD_PATH_BYTES};
pub use damage::{DamageRegion, DamageTracker, Rect};
pub use golden::{
    compare, screen_from_json, screen_to_json, Golden, GoldenCell, GoldenError, GoldenLine,
};
pub use grid::{
    Command, Cursor, Grid, Line, LineId, LineMarks, OutputScroll, ReflowReport, ShellMark, Size,
    MAX_COMBINING_PER_CELL, TAB_WIDTH,
};
pub use hyperlink::{HyperlinkTable, Link, DEFAULT_TABLE_MAX};
pub use image::{
    base64_decoded_len, decode_base64, parse_iterm2, parse_kitty, ImageAction, ImageCursor,
    ImageError, ImagePayload, ImagePlacement, ImageProtocol, ImageProtocols,
};
pub use keys::{encode, encode_char, encode_with_cursor_mode, is_control_byte, Key, KeyCode};
pub use modes::{
    mode_of, mode_state, Mode, ModeSpec, ModeState, Modes, MouseEncoding, MouseEncodingKind,
    MouseTracking, MODES,
};
pub use mouse::{
    encode_mouse, MouseButton, MouseEvent, MouseEventKind, MouseModifiers, UTF8_MAX_COORDINATE,
    X10_MAX_COORDINATE,
};
pub use osc52::{
    as_text as osc52_as_text, decode_calls as osc52_decode_calls,
    encode_base64 as osc52_encode_base64, read_reply as osc52_read_reply,
    reset_decode_calls as osc52_reset_decode_calls, Osc52Request, Osc52Selection,
    DEFAULT_MAX_BYTES as OSC52_DEFAULT_MAX_BYTES,
    MAX_PENDING_REQUESTS as OSC52_MAX_PENDING_REQUESTS,
};
pub use palette::{format_colour_spec, parse_colour_spec, OscColors, Palette};
pub use parser::{
    onlcr, Limits, Terminal, TerminalConfig, UnderlinePolicy, DEFAULT_SYNC_OUTPUT_TIMEOUT_MS,
};
pub use paste::{
    analyse_paste, analyse_paste_in, bracket, bracket_with, excerpt_of, normalise_newlines,
    strip_markers, Check, PasteDecision, PasteFinding, PASTE_END, PASTE_START,
};
pub use scrollback::{
    remove_orphans, Codec, DecodeError, ReflowProgress, RevFrom, Scrollback, ScrollbackConfig,
    DEFAULT_BLOCK_LINES, DEFAULT_HOT_LINES, DEFAULT_MEMORY_LINES,
};
pub use search::{Compiled, Match, Point, Progress, SearchError, SearchQuery, Searcher};
pub use snapshot::{Snapshot, SnapshotCell, SnapshotCursor, SnapshotLine};
pub use syntax::{
    highlight, CacheStats, HighlightOptions, Highlighter, RowCache, Slot, Span, SyntaxDef,
    SyntaxError,
};

/// The default scrollback limit.
///
/// So the default is here, the source is one, and `session` is supposed to
/// **read** it through `emuterra_termcore::DEFAULT_SCROLLBACK_LINES` rather than
/// restate it. Restating would create two tables that quietly diverge on the
/// first change.
pub const DEFAULT_SCROLLBACK_LINES: usize = 50_000;

/// The default bound on one escape sequence, in bytes./// It is the schema's
/// `terminal.max_sequence_len` default (4096) and it lives here for the same
/// reason [`DEFAULT_SCROLLBACK_LINES`] does: `termcore` is a lower layer and
/// must not depend on `session`, so the default is here, the source is one,
/// and `session` reads it through this constant rather than restating it.
pub const DEFAULT_MAX_SEQUENCE_BYTES: usize = 4096;

/// The default number of lines that may carry `OSC 133` marks.
///
/// It is the schema's `terminal.shell_marks_max` default (10 000) and it
/// lives here for the same reason [`DEFAULT_MAX_SEQUENCE_BYTES`] does:
/// `termcore` is a lower layer and must not depend on `session`, so the
/// default is here, the source is one, and `session` reads it through this
/// constant rather than restating it.
pub const DEFAULT_SHELL_MARKS_MAX: usize = 10_000;

/// The default budget of the history's re-lay, in milliseconds.
///
/// It is the schema's `terminal.reflow_budget_ms` default (8) and it lives
/// here for the same reason [`DEFAULT_MAX_SEQUENCE_BYTES`] does: `termcore` is
/// a lower layer and must not depend on `session`, so the default is here,
/// the source is one, and `session` reads it through this constant rather
/// than restating it.
pub const DEFAULT_REFLOW_BUDGET_MS: u64 = 8;
