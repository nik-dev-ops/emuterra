//! `vte` feeds the grid: `impl Perform`.
//!
//! ## Why exactly `Perform` and not our own parser
//!
//! `vte` 0.15 **already keeps a partial UTF-8 between calls** (`partial_utf8`
//! and `advance_partial_utf8` in its `lib.rs`). That is why `Terminal::advance`
//! is exactly `parser.advance(self, bytes)` with an arbitrary byte cut and has
//! nothing to do around it — and there is no version of ours that could drift
//! away from `vte`. `tests/chunking.rs` checks all `len(bytes) - 1` cuts; that is
//! a test that fails if the `vte` version ever changes and it stops doing that.
//!
//! ## How the parameters are read
//!
//! `vte::Params` gives no access to the arrays, only `iter()` over slices of
//! `&[u16]` (each element can have subparameters after `:`). So the parameters
//! are read **once** into `Vec<Vec<u16>>`, and both the main values and the
//! subparameters are read from it. `CSI 1;;31m` arrives from `vte` as
//! `[[1], [0], [31]]` — an empty parameter is **zero**, not absent; that is why
//! the `param_or` helper turns zero into a default, while for SGR zero is read
//! as zero because `SGR 0` really does mean "reset".

use vte::{Params, Perform};

use crate::attrs::{CellAttrs, Underline};
use crate::color::{Color, Rgb};
use crate::grid::{Grid, OutputScroll, ReflowReport, ShellMark};
use crate::palette::{OscColors, Palette};
use crate::snapshot::Snapshot;

/// The answer to the **primary DA** query (`CSI Ps c`).
///
/// The bytes, and not the parts: the reply is one string on the wire, and a
/// reply assembled from parts is a reply whose parts can drift apart. What
/// each number means is written down in [`Terminal::device_attributes`].
const PRIMARY_DA_REPLY: &[u8] = b"\x1b[?62;1;2;6;22c";

/// The default **synchronised output** hold, in milliseconds
/// (`terminal.sync_output_timeout_ms`).
///
/// DEC mode `2026` is set and reset by the program, and a program that sets
/// it and never resets it — because it crashed, or because it is waiting for
/// an answer that is not coming — must not freeze the screen for ever. So the
/// hold has a **safety timeout**, and 150 ms is the number the terminals that
/// implement the mode use: long enough for a full-screen redraw to finish,
/// short enough that a frozen program is a blink and not a dead window.
///
/// It lives here and not in `emuterra-session` for the same reason
/// [`crate::DEFAULT_SCROLLBACK_LINES`] does: `termcore` is a lower layer and
/// must not depend on `session`, so the default is here, the source is one,
/// and the schema is **checked** against it
/// (`crates/emuterra-termcore/tests/modes.rs`).
pub const DEFAULT_SYNC_OUTPUT_TIMEOUT_MS: u64 = 150;

/// The **secondary DA** version parameter (`Pv`).
///
/// `ctlseqs` calls it "the firmware version (for xterm, this was originally
/// the XFree86 patch number, starting with 95)". Emuterra has no firmware, so
/// the number is the **terminal core's own version counter**: it starts at 1,
/// it is deliberately **independent of the SSH transport** (`russh`) and of
/// the build, and it changes only when the terminal engine's answer to a
/// program changes. `0` is not used — `ctlseqs` gives the VT100 (`Pp = 0`)
/// form no version at all.
const SECONDARY_DA_VERSION: u16 = 1;

/// The bounds a terminal is built with.
///
/// ## Why this is a struct and not three arguments
///
/// The three numbers are the three a person configures — `terminal.scrollback_lines`,
/// `terminal.max_sequence_len` and `images.max_decode_bytes` — and they arrive
/// together from the schema. They were three constants and three constructor
/// arguments before, and `OSC_MAX_BYTES` was the reason `terminal.max_sequence_len`
/// was a key with **no reader**.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    /// How many lines of scrollback the grid keeps (`0` = unbounded).
    pub scrollback: usize,
    /// How many of the newest lines stay as plain `Line`s.
    ///
    /// The schema's `terminal.scrollback_hot_lines` (2 000). The lines a
    /// person scrolls back to are the ones that are read most often, and they
    /// are the ones that must not have to be decoded out of a block.
    pub scrollback_hot_lines: usize,
    /// How many lines one compressed block holds.
    ///
    /// The schema's `terminal.scrollback_block_lines` (256).
    pub scrollback_block_lines: usize,
    /// How many lines stay **in memory**; the older ones go to the spill file.
    ///
    /// The schema's `terminal.scrollback_spill_lines` (200 000).
    pub scrollback_memory_lines: usize,
    /// The largest escape sequence (`OSC`/`DCS`) the terminal accepts, in bytes.
    pub sequence_bytes: usize,
    /// The largest inline-image payload, in bytes.
    pub inline_image_bytes: usize,
    /// How many lines may carry `OSC 133` marks at most.
    ///
    /// The schema's `terminal.shell_marks_max` (10 000). `0` means **no
    /// marks at all**: a program that emits `OSC 133` then costs nothing,
    /// which is what the bound is for.
    pub shell_marks_max: usize,
    /// Whether a width change **re-lays** the rows or **truncates** them.
    ///
    /// The schema's `terminal.reflow`. `false` is the "dumb pipe" behaviour:
    /// the rows are cut at the new width and the text that does not fit is
    /// gone.
    pub reflow: bool,
    /// How much of the **history's** re-lay one frame may do, in
    /// milliseconds.
    ///
    /// The schema's `terminal.reflow_budget_ms`. The screen is re-laid at
    /// once when the window is resized; the history is a million lines and
    /// is re-laid in pieces, one frame's worth at a time.
    pub reflow_budget_ms: u64,
    /// Whether the terminal does grapheme cluster processing (mode `2027`).
    ///
    /// The grid clusters a ZWJ sequence into one wide cell and merges a
    /// combining mark into the cell before it, so the capability is real; the
    /// switch says whether the terminal **claims** it when a program asks
    /// (`DECRQM`).
    pub grapheme_clustering: bool,
}

impl Default for Limits {
    /// The bounds of a terminal that was given no configuration.
    ///
    /// Every number is the schema's default, read through the crate's own
    /// constants — never written out here a second time.
    fn default() -> Self {
        Limits {
            scrollback: crate::DEFAULT_SCROLLBACK_LINES,
            scrollback_hot_lines: crate::scrollback::DEFAULT_HOT_LINES,
            scrollback_block_lines: crate::scrollback::DEFAULT_BLOCK_LINES,
            scrollback_memory_lines: crate::scrollback::DEFAULT_MEMORY_LINES,
            sequence_bytes: crate::DEFAULT_MAX_SEQUENCE_BYTES,
            inline_image_bytes: crate::image::DEFAULT_MAX_INLINE_IMAGE_BYTES,
            shell_marks_max: crate::DEFAULT_SHELL_MARKS_MAX,
            reflow: true,
            reflow_budget_ms: crate::DEFAULT_REFLOW_BUDGET_MS,
            grapheme_clustering: true,
        }
    }
}

/// Which SGR underlines to draw (`terminal.underlines`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnderlinePolicy {
    /// Draw no SGR underlines.
    None,
    /// Keep non-single styles distinct from detected links.
    #[default]
    Distinct,
    /// Draw every SGR underline style.
    All,
}

/// Everything a terminal is built with, as **one** value.
///
/// ## Why this is a struct and not three arguments
///
/// The same reason [`Limits`] is: the three things a person configures arrive
/// together from the schema, and a terminal built with one bound from the
/// schema and two defaults is a terminal that is half-configured. The palette
/// and the colour policy join them here because they are the same decision —
/// *how this session draws* — and because the **reset target** of `OSC 104` is
/// the configured palette, which a caller that only passed the live one could
/// not have said.
#[derive(Clone, Debug)]
pub struct TerminalConfig {
    /// The bounds: scrollback, sequence length, image size, clustering.
    pub limits: Limits,
    /// The palette this session draws with, and the one `OSC 104` restores.
    pub palette: Palette,
    /// What a program may do with that palette (`terminal.osc_colors`).
    pub osc_colors: OscColors,
    /// Where the scrollback spills to (`terminal.scrollback_spill_dir`).
    ///
    /// `None` = nothing is ever spilled, and the whole history stays in
    /// memory. The path is **data** and not a constant, because the directory
    /// is a person's setting and this crate must not know where a person's
    /// files live.
    pub scrollback_spill_dir: Option<std::path::PathBuf>,
    /// Whether the terminal follows the links a program opens (`OSC 8`).
    ///
    /// `terminal.hyperlinks`. `false` = the sequence is read and ignored, so
    /// a program that opens a million links costs nothing.
    pub hyperlinks: bool,
    /// Whether plain output URLs are clickable (`terminal.url_detection`).
    pub url_detection: bool,
    /// Which SGR underline styles are drawn (`terminal.underlines`).
    pub underlines: UnderlinePolicy,
    /// How many links the table holds at most (`terminal.hyperlink_table_max`).
    ///
    /// The table is untrusted input: a program that opens a million distinct
    /// links must not be able to make the terminal grow without a bound.
    pub hyperlink_table_max: usize,
    /// Whether the terminal follows the working directory a program reports
    /// (`OSC 7`).
    ///
    /// `terminal.cwd_tracking`.
    pub cwd_tracking: bool,
    /// The cap on an `OSC 52` payload, in **encoded** bytes
    /// (`terminal.osc52_max_bytes`).
    pub osc52_max_bytes: usize,
    /// How long a **synchronised output** hold lasts, in milliseconds
    /// (`terminal.sync_output_timeout_ms`).
    ///
    /// `0` = no timeout: the frame is held until the program resets the
    /// mode. It is the person's choice, and the default is the number
    /// [`crate::DEFAULT_SYNC_OUTPUT_TIMEOUT_MS`] carries.
    pub sync_output_timeout_ms: u64,
    /// The inline-image protocols, **in the order they are tried**
    /// (`images.protocols`).
    ///
    /// The order is the person's, and it is **data** here for the same reason
    /// the palette is: the engine must not depend on the schema, and the engine
    /// is where the **decoding** is.
    pub image_protocols: crate::image::ImageProtocols,
}

impl Default for TerminalConfig {
    /// The configuration of a terminal that was given none.
    fn default() -> Self {
        TerminalConfig {
            limits: Limits::default(),
            palette: Palette::default(),
            osc_colors: OscColors::default(),
            scrollback_spill_dir: None,
            hyperlinks: true,
            url_detection: true,
            underlines: UnderlinePolicy::default(),
            hyperlink_table_max: crate::hyperlink::DEFAULT_TABLE_MAX,
            cwd_tracking: true,
            osc52_max_bytes: crate::osc52::DEFAULT_MAX_BYTES,
            image_protocols: crate::image::ImageProtocols::default_order(),
            sync_output_timeout_ms: crate::DEFAULT_SYNC_OUTPUT_TIMEOUT_MS,
        }
    }
}

impl TerminalConfig {
    /// The scrollback's **shape**, out of this configuration.
    ///
    /// One function, so that the four numbers cannot be read from two places
    /// and disagree: the limit and the three sizes are the [`Limits`]' and the
    /// directory is the configuration's own.
    pub fn scrollback_config(&self) -> crate::scrollback::ScrollbackConfig {
        crate::scrollback::ScrollbackConfig {
            limit: self.limits.scrollback,
            hot_lines: self.limits.scrollback_hot_lines,
            block_lines: self.limits.scrollback_block_lines,
            memory_lines: self.limits.scrollback_memory_lines,
            spill_dir: self.scrollback_spill_dir.clone(),
            codec: crate::scrollback::Codec::Deflate,
        }
    }
}

/// The text a program printed, as a terminal **sees** it.
///
/// ## Why this exists
///
/// A program writes line feeds. The **pty** in between turns each of them into
/// a carriage return and a line feed — the tty's `ONLCR` — and that is what
/// the terminal receives. A line feed on its own moves the cursor **down** and
/// leaves the column where it was, so a multi-line text written straight into
/// the grid draws every line where the previous one ended: a **staircase**,
/// and not what a program produces.
///
/// The output of a shell arrives through the pty and has the carriage returns
/// already in it. Text that is put into the grid **directly** has to ask for
/// the same translation, or the picture is not the one a person would see on
/// their own terminal.
///
/// ## Why the carriage returns are normalised first
///
/// Because a text that already carries `\r\n` must not get a second carriage
/// return: the extra `\r` moves the cursor to column 0 a second time. That is
/// harmless at the start of a line and **eats the text before it** in the
/// middle of one.
pub fn onlcr(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Whether `bytes` holds an `ESC ]` — the start of an `OSC`.
///
/// A trailing `ESC` is **not** one: the byte after it is in the next read.
fn starts_an_osc(bytes: &[u8]) -> bool {
    let mut from = 0;
    while let Some(at) = bytes[from..].iter().position(|b| *b == 0x1b) {
        let at = from + at;
        match bytes.get(at + 1) {
            Some(b']') => return true,
            Some(_) => from = at + 1,
            None => return false,
        }
    }
    false
}

/// The most pending inline-image placements a terminal holds before the front
/// end drains them.
///
/// The schema's `images.max_concurrent` default is 64; that setting does not
/// reach [`TerminalConfig`], so the termcore side carries the same documented
/// bound (CODE-B-6). A program in a background pane cannot accumulate more,
/// and the oldest placement is dropped first.
const MAX_PENDING_IMAGE_PLACEMENTS: usize = 64;

/// The most payload bytes all pending inline-image placements may hold
/// together.
///
/// 64 MiB: twice the default ceiling on one image, so a few ordinary images
/// fit while a hidden pane is never drained. Older placements are dropped
/// first (CODE-B-6).
const MAX_PENDING_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// The bytes a pending placement keeps alive: its stored payload text or raw
/// bytes.
fn image_payload_bytes(payload: &crate::image::ImagePayload) -> usize {
    match payload {
        crate::image::ImagePayload::Raw(bytes) => bytes.len(),
        crate::image::ImagePayload::Base64 { text, .. } => text.len(),
    }
}

/// Where [`Terminal::bound_osc`] is in the stream it is scanning.
///
/// The scanner mirrors **exactly** what `vte` 0.15 does with an `OSC`, because
/// the two must never disagree about where a sequence ends: `BEL`, `CAN` and
/// `SUB` end it, `ESC` ends it and starts a new escape, and everything else —
/// `0x9C` included — is payload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum OscState {
    /// Ordinary bytes; looking for the `ESC` that may start an `OSC`.
    #[default]
    Ground,
    /// An `ESC` was the last byte of the last call and has **not** been fed yet.
    GroundEscape,
    /// Inside `ESC ] …`: the bytes are held in the terminal's own buffer.
    Osc,
    /// Inside an `OSC` whose last byte was an `ESC`: `ESC \` ends it, anything
    /// else aborts it.
    OscEscape,
    /// The `OSC` is over the bound: its bytes are dropped up to the terminator.
    Drop,
    /// Dropping, and the last byte was an `ESC`.
    DropEscape,
}

/// Parser + grid in one, and the only place the input enters through.
pub struct Terminal {
    parser: vte::Parser,
    grid: Grid,
    /// The replies the terminal has to send back (`DSR`).
    replies: Vec<Vec<u8>>,
    /// The content of the current `DCS` **or `APC`** sequence.
    ///
    /// `vte` delivers APC (`ESC _ … ESC \`, which is how kitty graphics arrive) through the
    /// same `put`/`unhook` pair as DCS, and only the `action` byte in [`Perform::hook`] says
    /// which. An earlier version of the image work **ignored** that byte, so a kitty image
    /// was collected byte by byte and then cleared — parsed perfectly and thrown away.
    dcs: Vec<u8>,
    /// What [`Terminal::dcs`] is collecting: `P` for DCS, `_` for APC.
    dcs_action: u8,
    /// The inline images parsed out of the escape stream, oldest first.
    images: Vec<crate::image::ImagePlacement>,
    /// The bounds this terminal was built with.
    limits: Limits,
    /// A partially received APC, carried across [`Terminal::advance`] calls.
    ///
    /// **It has to be**, and not only for tidiness: a pty read is whatever size the pipe
    /// happened to have, so a 70 KB image arrives in dozens of pieces and the `ESC _` is in
    /// the first of them and the terminator in the last. A scanner that only looked inside
    /// one buffer would see every image that arrived whole and none that did not — which is
    /// the smaller half, and the one nobody would report as broken.
    pending_apc: Vec<u8>,
    /// Where the `OSC` guard is (CODE-B-1).
    osc_state: OscState,
    /// The `OSC` in progress, `ESC ]` included — never longer than the bound.
    ///
    /// `vte` 0.15 with its `std` feature appends every `OSC` byte to a `Vec`
    /// that is cleared only when the sequence ends, so an `OSC` that never ends
    /// grew that `Vec` with everything the far end printed. The terminal
    /// therefore holds the sequence **itself**, bounded, and hands `vte` a whole
    /// sequence or nothing at all.
    osc_buffer: Vec<u8>,
    /// The palette this session was **built with** — the reset target of
    /// `OSC 104` and `OSC 110`–`112`.
    ///
    /// A separate value from the live palette, and that is the whole point: a
    /// reset must restore *the palette the person configured*, not the xterm
    /// default the renderer used to own.
    configured_palette: Palette,
    /// What a program may do with the palette (`terminal.osc_colors`).
    osc_colors: OscColors,
    /// Whether the links a program opens are followed (`terminal.hyperlinks`).
    hyperlinks: bool,
    /// The configured SGR underline policy.
    underlines: UnderlinePolicy,
    /// Whether the working directory a program reports is followed
    /// (`terminal.cwd_tracking`).
    cwd_tracking: bool,
    /// The `OSC 52` requests a program made, waiting to be answered.
    ///
    /// **Bounded**, because the requests come from the remote end: a server
    /// that sends a million of them must not be able to make the terminal grow
    /// without a limit. The oldest request is dropped when the queue is full,
    /// because a **newer** request is the one the program cares about most.
    osc52_requests: Vec<crate::osc52::Osc52Request>,
    /// The cap on an `OSC 52` payload, in encoded bytes.
    osc52_max_bytes: usize,
    /// The size of **one cell** in pixels, when the caller knows it.
    ///
    /// `None` = the terminal does not know how big a cell is, and the
    /// text-area size **in pixels** (`CSI 14 t`) is not answered.
    cell_pixels: Option<(u16, u16)>,
    /// The inline-image protocols, in the order they are tried.
    image_protocols: crate::image::ImageProtocols,
    /// Why the last inline image was **not** read, when it was an image and
    /// the person had switched its protocol off.
    ///
    /// `None` when there was nothing to say. A protocol that is off is a
    /// **setting** the person wrote, and a setting that silently stops the
    /// pictures is a setting nobody can fix.
    image_refusal: Option<String>,
    /// The frame the terminal **holds** while a program asks for synchronised
    /// output (DEC mode `2026`).
    ///
    /// `None` when no program is asking. The frame is the screen as it was
    /// when the mode was set, and it is what the person sees until the reset
    /// (`CSI ? 2026 l`) or the hold times out.
    sync_frame: Option<Snapshot>,
    /// When the hold began — the clock the **timeout** is measured against.
    sync_started: Option<std::time::Instant>,
    /// How long the hold lasts, in milliseconds
    /// (`terminal.sync_output_timeout_ms`).
    sync_output_timeout_ms: u64,
    bell_pending: bool,
    bell_last_event: Option<std::time::Instant>,
}

impl Terminal {
    /// A new terminal `cols` × `rows` with the default bounds.
    pub fn new(cols: u16, rows: u16) -> Self {
        Self::with_limits(cols, rows, Limits::default())
    }

    /// A new terminal with the given bounds.
    ///
    /// This is the constructor the product uses: the window reads the schema
    /// and hands the numbers over (`terminal.scrollback_lines`,
    /// `terminal.max_sequence_len`, `images.max_decode_bytes`), and the
    /// terminal asks for nothing itself.
    pub fn with_limits(cols: u16, rows: u16, limits: Limits) -> Self {
        Self::with_config(
            cols,
            rows,
            TerminalConfig {
                limits,
                ..TerminalConfig::default()
            },
        )
    }

    /// A new terminal with the whole configuration: the bounds, the palette it
    /// draws with and what a program may do with that palette.
    ///
    /// The palette is **data** here, and it is data because a program can
    /// change it (`OSC 4`): the renderer reads the palette out of the snapshot
    /// every frame, so the only way a change can reach the pixels is for the
    /// terminal to hold it.
    pub fn with_config(cols: u16, rows: u16, config: TerminalConfig) -> Self {
        let mut grid = Grid::with_scrollback_config(cols, rows, config.scrollback_config());
        *grid.palette_mut() = config.palette.clone();
        grid.set_hyperlink_table_max(config.hyperlink_table_max);
        // How many lines may carry `OSC 133` marks (`terminal.shell_marks_max`).
        grid.set_shell_marks_max(config.limits.shell_marks_max);
        // The schema's `terminal.reflow`: `false` truncates the rows at the
        // new width instead of re-laying them.
        grid.set_reflow_enabled(config.limits.reflow);
        Terminal {
            parser: vte::Parser::new(),
            grid,
            replies: Vec::new(),
            dcs: Vec::new(),
            dcs_action: 0,
            images: Vec::new(),
            limits: config.limits,
            pending_apc: Vec::new(),
            osc_state: OscState::Ground,
            osc_buffer: Vec::new(),
            configured_palette: config.palette,
            osc_colors: config.osc_colors,
            hyperlinks: config.hyperlinks,
            underlines: config.underlines,
            cwd_tracking: config.cwd_tracking,
            osc52_requests: Vec::new(),
            osc52_max_bytes: config.osc52_max_bytes,
            cell_pixels: None,
            image_protocols: config.image_protocols,
            image_refusal: None,
            sync_frame: None,
            sync_started: None,
            sync_output_timeout_ms: config.sync_output_timeout_ms,
            bell_pending: false,
            bell_last_event: None,
        }
    }

    /// A new terminal with an explicit scrollback limit (`0` = unbounded).
    pub fn with_scrollback(cols: u16, rows: u16, limit: usize) -> Self {
        let limits = Limits {
            scrollback: limit,
            ..Limits::default()
        };
        Self::with_limits(cols, rows, limits)
    }

    /// Pulls the **APC** sequences (`ESC _ …`) out of `bytes` and returns the rest.
    ///
    /// ## Why this exists, measured
    ///
    /// `vte` 0.15.0 — the newest version on crates.io — sends `ESC _` to its
    /// `State::SosPmApcString` and **never calls the performer again**. There is no `hook`,
    /// no `put`, no `unhook`: `advance_esc` has `0x5E..=0x5F => self.state =
    /// State::SosPmApcString` and the bytes vanish.
    ///
    /// A probe performer, over `ESC _ G f=100,a=T,i=7;AAAA ESC \`:
    ///
    /// ```text
    /// (no output at all — not one callback)
    /// ```
    ///
    /// ## What this scanner can and cannot do
    ///
    /// It finds `ESC _` and reads to the first `ESC \`, `BEL` or `0x9C`. All three are
    /// **outside the base64 alphabet** and outside a kitty header's printable keys, so for
    /// well-formed input the end is unambiguous.
    ///
    /// The one thing it cannot know is whether the `ESC _` it found was a real sequence or
    /// bytes **inside** another sequence's payload — a `CSI` parameter string, an `OSC`
    /// title. The cost of getting that wrong is that one image's worth of bytes is removed
    /// from the stream and shown instead of printed, which is a visible fault rather than a
    /// silent one; and no terminal in the wild puts `ESC _` inside another sequence, because
    /// there is no reason to. The honest summary.
    fn take_apc(
        bytes: &[u8],
        images: &mut Vec<(usize, crate::image::ImagePlacement)>,
        pending: &mut Vec<u8>,
        max: usize,
        protocols: &crate::image::ImageProtocols,
        refusal: &mut Option<String>,
    ) -> Vec<u8> {
        const APC: u8 = 0x1b;
        const UNDERSCORE: u8 = b'_';
        // A sequence left half-received by the last call goes **first**, before anything in
        // this one, so the two halves join.
        let mut buffer: Vec<u8> = Vec::with_capacity(pending.len() + bytes.len());
        if !pending.is_empty() {
            buffer.extend_from_slice(pending);
            pending.clear();
        }
        buffer.extend_from_slice(bytes);
        let bytes: &[u8] = &buffer;
        pending.clear();

        let mut rest = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != APC || i + 1 >= bytes.len() || bytes[i + 1] != UNDERSCORE {
                rest.push(bytes[i]);
                i += 1;
                continue;
            }
            // From the `_`. The terminator is one of three bytes and none is in base64.
            let start = i + 2;
            let mut end = None;
            let mut j = start;
            while j < bytes.len() {
                match bytes[j] {
                    0x07 | 0x9c => {
                        end = Some((j, j + 1));
                        break;
                    }
                    APC if j + 1 < bytes.len() && bytes[j + 1] == b'\\' => {
                        end = Some((j, j + 2));
                        break;
                    }
                    _ => j += 1,
                }
            }
            let Some((body_end, next)) = end else {
                // **No terminator in this buffer.** Two cases, and they are different: the
                // buffer is the end of the stream, or the stream continues. The terminal
                // cannot tell which, so the half is **kept** for the next call.
                if bytes.len() - i <= max {
                    pending.extend_from_slice(&bytes[i..]);
                }
                break;
            };
            if body_end - start <= max {
                match protocols.read_kitty(&bytes[start..body_end], max) {
                    Ok(placement) => {
                        // The offset in the stream **without** the APCs: where the cursor
                        // must be when the image is anchored.
                        images.push((rest.len(), placement));
                    }
                    Err(error) => {
                        // A protocol that is **switched off** is said; the other
                        // failures stay silent, as they always were.
                        if matches!(error, crate::image::ImageError::ProtocolsDisabled { .. }) {
                            *refusal = Some(error.reason());
                        }
                    }
                }
            }
            i = next;
        }
        rest
    }

    /// How many payload bytes one `OSC` may hold before it is dropped.
    ///
    /// The largest of the three bounds that apply to an `OSC`: the generic
    /// sequence bound (`terminal.max_sequence_len`), the clipboard's
    /// (`terminal.osc52_max_bytes`) and the image's (`images.max_decode_bytes`).
    /// The narrower bounds are still applied where the sequence is understood —
    /// this one exists so that a sequence that is **never terminated** cannot
    /// grow without a limit (CODE-B-1).
    pub fn osc_payload_bound(&self) -> usize {
        self.limits
            .sequence_bytes
            .max(self.osc52_max_bytes)
            .max(self.limits.inline_image_bytes)
    }

    /// How many payload bytes of the `OSC` in progress the terminal is holding.
    ///
    /// `vte` can never hold more than this: a whole `OSC` is handed to it at
    /// once or not at all.
    pub fn pending_osc_bytes(&self) -> usize {
        self.osc_buffer.len().saturating_sub(2)
    }

    /// Bounds the `OSC` sequences in `bytes` and returns what may be fed to `vte`.
    ///
    /// ## Why this exists
    ///
    /// `vte` 0.15 stores `OSC` bytes in a `Vec` (`osc_raw`) that is cleared only
    /// when the sequence ends, and `Terminal::osc_dispatch` — the one place the
    /// 4 KiB bound lives — never runs for a sequence that never ends. A program
    /// that writes `ESC ] 0 ;` and then prints forever grew the parser's memory
    /// with everything it printed. The `put` bound covers `DCS` and
    /// [`Terminal::take_apc`] covers `APC`; this is the third and last one.
    ///
    /// ## What it does
    ///
    /// A whole `OSC` is held here — at most [`Terminal::osc_payload_bound`]
    /// payload bytes — and fed to `vte` only when it ends inside the bound. An
    /// `OSC` that passes the bound is dropped up to its terminator and `vte`
    /// never sees a byte of it, so nothing is dispatched and nothing is kept.
    /// The state lives in the terminal, so a sequence cut by a pty read is
    /// carried to the next call like every other partial sequence.
    ///
    /// Like [`Terminal::take_apc`] this is a **scanner** and not a state
    /// machine: it cannot know whether the `ESC ]` it found was a real sequence
    /// or bytes inside another sequence's payload. No terminal in the wild puts
    /// one there, and the cost of being wrong is one dropped run of bytes.
    fn bound_osc<'a>(&mut self, bytes: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
        // The common case costs **nothing**: a read that neither starts an `OSC`
        // nor ends on an `ESC` that might start one is fed to `vte` as it is.
        if self.osc_state == OscState::Ground
            && bytes.last() != Some(&0x1b)
            && !starts_an_osc(bytes)
        {
            return std::borrow::Cow::Borrowed(bytes);
        }
        let bound = self.osc_payload_bound();
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let byte = bytes[i];
            match self.osc_state {
                OscState::Ground => {
                    if byte == 0x1b {
                        self.osc_state = OscState::GroundEscape;
                        i += 1;
                        continue;
                    }
                    // The common case: a run of ordinary bytes up to the next `ESC`.
                    let rest = &bytes[i..];
                    let run = rest.iter().position(|b| *b == 0x1b).unwrap_or(rest.len());
                    out.extend_from_slice(&rest[..run]);
                    i += run;
                }
                OscState::GroundEscape => {
                    if byte == b']' {
                        self.osc_buffer.clear();
                        self.osc_buffer.extend_from_slice(b"\x1b]");
                        self.osc_state = OscState::Osc;
                        i += 1;
                    } else {
                        // Not an `OSC`: the `ESC` is an ordinary one and is fed now.
                        out.push(0x1b);
                        self.osc_state = OscState::Ground;
                    }
                }
                OscState::Osc => match byte {
                    0x07 | 0x18 | 0x1a => {
                        self.osc_buffer.push(byte);
                        out.extend_from_slice(&self.osc_buffer);
                        self.osc_buffer.clear();
                        self.osc_state = OscState::Ground;
                        i += 1;
                    }
                    _ => {
                        if self.pending_osc_bytes() >= bound {
                            // Over the bound: nothing of this `OSC` has been fed, so
                            // there is nothing to take back — it is dropped whole.
                            self.osc_buffer.clear();
                            self.osc_state = OscState::Drop;
                            i += 1;
                        } else {
                            self.osc_buffer.push(byte);
                            if byte == 0x1b {
                                self.osc_state = OscState::OscEscape;
                            }
                            i += 1;
                        }
                    }
                },
                OscState::OscEscape => {
                    if byte == b'\\' {
                        self.osc_buffer.push(byte);
                        out.extend_from_slice(&self.osc_buffer);
                        self.osc_buffer.clear();
                        self.osc_state = OscState::Ground;
                        i += 1;
                    } else {
                        // `vte` ends an `OSC` on `ESC` and starts a new escape from it.
                        // `CAN` ends the sequence the same way and is ignored by
                        // `execute`, so the held sequence is ended with it and the `ESC`
                        // is fed as the start of whatever comes next.
                        self.osc_buffer.pop();
                        out.extend_from_slice(&self.osc_buffer);
                        self.osc_buffer.clear();
                        out.push(0x18);
                        self.osc_state = OscState::GroundEscape;
                    }
                }
                OscState::Drop => match byte {
                    0x07 | 0x18 | 0x1a => {
                        self.osc_state = OscState::Ground;
                        i += 1;
                    }
                    0x1b => {
                        self.osc_state = OscState::DropEscape;
                        i += 1;
                    }
                    _ => i += 1,
                },
                OscState::DropEscape => {
                    if byte == b'\\' {
                        self.osc_state = OscState::Ground;
                        i += 1;
                    } else {
                        // The `ESC` was not a string terminator: it starts a new escape,
                        // and the byte after it is looked at again.
                        self.osc_state = OscState::GroundEscape;
                    }
                }
            }
        }
        std::borrow::Cow::Owned(out)
    }

    /// Feeds bytes.
    pub fn advance(&mut self, bytes: &[u8]) {
        // The `OSC` bound, **before** anything else (see [`Terminal::bound_osc`]): `vte`
        // itself cannot bound a sequence that never ends.
        let bounded = self.bound_osc(bytes);
        let bytes: &[u8] = &bounded;
        // The APC pre-pass, **before** `vte` (see [`Terminal::take_apc`] for why it has to
        // be here and not in a hook). It is a whole-buffer scan, so it costs one pass over
        // the bytes the program sent — which is the same cost `vte` is already paying, and
        // not a per-frame cost: `advance` is called with what the pty read.
        let mut apcs: Vec<(usize, crate::image::ImagePlacement)> = Vec::new();
        let mut refusal: Option<String> = None;
        let without_apc = Self::take_apc(
            bytes,
            &mut apcs,
            &mut self.pending_apc,
            self.limits.inline_image_bytes,
            &self.image_protocols,
            &mut refusal,
        );
        if refusal.is_some() {
            self.image_refusal = refusal;
        }
        // The bytes are fed **up to each image's offset** and the image is anchored then, so
        // the cell it records is the one the cursor was in when the image arrived — not the
        // one it was in before the whole read (an image at the pane's top-left).
        let mut fed = 0;
        for (offset, placement) in apcs {
            let offset = offset.min(without_apc.len());
            if offset > fed {
                self.advance_vte(&without_apc[fed..offset]);
                fed = offset;
            }
            self.take_image(Ok(placement));
        }
        if fed < without_apc.len() {
            self.advance_vte(&without_apc[fed..]);
        }
    }

    /// Takes one BEL event, rate limited to one event every 200 ms.
    pub fn take_bell_event(&mut self, now: std::time::Instant) -> bool {
        if !std::mem::take(&mut self.bell_pending) {
            return false;
        }
        if self
            .bell_last_event
            .is_some_and(|last| now.duration_since(last) < std::time::Duration::from_millis(200))
        {
            return false;
        }
        self.bell_last_event = Some(now);
        true
    }

    /// Hands bytes to `vte`, which is what the original [`Terminal::advance`] did.
    fn advance_vte(&mut self, bytes: &[u8]) {
        // `Parser::advance` needs `&mut Parser` and `&mut self` at the same time,
        // and `self` contains the parser. The parser is therefore taken out for
        // a moment and put back — **no state is lost**, and it is precisely that
        // state (`partial_utf8`) that carries a partial character between two
        // `advance()` calls.
        let mut parser = std::mem::replace(&mut self.parser, vte::Parser::new());
        parser.advance(self, bytes);
        self.parser = parser;
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// The **live** palette: the one a program may have changed.
    pub fn palette(&self) -> &Palette {
        self.grid.palette()
    }

    pub fn palette_mut(&mut self) -> &mut Palette {
        self.grid.palette_mut()
    }

    /// The palette this session was **built with** — the reset target of
    /// `OSC 104` and `OSC 110`–`112`.
    pub fn configured_palette(&self) -> &Palette {
        &self.configured_palette
    }

    /// Installs a new configured palette — the person changed `terminal.palette`
    /// or one of its overrides while the session runs. The live palette becomes it
    /// too: an explicit choice wins over what a program set before it.
    pub fn set_configured_palette(&mut self, palette: Palette) {
        *self.grid.palette_mut() = palette.clone();
        self.configured_palette = palette;
    }

    /// Changes what a program may do with the palette from now on.
    pub fn set_osc_colors(&mut self, policy: OscColors) {
        self.osc_colors = policy;
    }

    /// What a program may do with the palette (`terminal.osc_colors`).
    pub fn osc_colors(&self) -> OscColors {
        self.osc_colors
    }

    /// The golden result: a comparable snapshot of the screen.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot::from_grid(&self.grid)
    }

    /// The frame the person **sees** — the screen, or the frame that is being
    /// held while a program asks for synchronised output.
    ///
    /// ## Why the two are not the same
    ///
    /// DEC mode `2026` says: *between the set and the reset, do not show the
    /// intermediate frames*. A program that redraws the whole screen (a `vim`,
    /// an `htop`) writes it in pieces, and a terminal that shows every piece
    /// flickers. So the terminal keeps the frame it had and shows that one
    /// until the program says it is done.
    ///
    /// The **live** screen is still there — it is what the program wrote, and
    /// what the copy buffer, the search and the scrollback hold. Only the
    /// picture is held back.
    pub fn presented_snapshot(&self) -> Snapshot {
        match &self.sync_frame {
            Some(frame) if !self.sync_hold_expired() => frame.clone(),
            _ => self.snapshot(),
        }
    }

    /// Whether the terminal is **holding** a frame for a program that asked
    /// for synchronised output.
    ///
    /// `false` when no program asked, and `false` when the hold has **timed
    /// out**: a program that sets the mode and never resets it — because it
    /// crashed, or because it is waiting for an answer that is not coming —
    /// must not freeze the screen for ever.
    pub fn sync_output_holding(&self) -> bool {
        self.sync_frame.is_some() && !self.sync_hold_expired()
    }

    /// Whether the hold has run out of time.
    ///
    /// A timeout of `0` is **no timeout**: the frame is held until the
    /// program resets the mode, which is what a person who writes
    /// `terminal.sync_output_timeout_ms = 0` asks for.
    fn sync_hold_expired(&self) -> bool {
        if self.sync_output_timeout_ms == 0 {
            return false;
        }
        self.sync_started
            .map(|started| {
                started.elapsed() >= std::time::Duration::from_millis(self.sync_output_timeout_ms)
            })
            .unwrap_or(false)
    }

    pub fn scrollback_len(&self) -> usize {
        self.grid.scrollback_len()
    }

    pub fn scrollback_text(&self) -> String {
        self.grid.scrollback_text()
    }

    pub fn scrollback_limit(&self) -> usize {
        self.grid.scrollback_limit()
    }

    /// The scrollback itself — the bytes it holds, the file it spills into
    /// and the last thing that went wrong.
    ///
    /// Forwarded for the same reason every viewport method here is: the parser
    /// and the grid are two views of one buffer, and a caller that has to ask
    /// the grid through the terminal is a caller that gets two answers.
    pub fn scrollback(&self) -> &crate::scrollback::Scrollback {
        self.grid.scrollback()
    }

    /// How far the **viewport** is scrolled back, in lines. `0` is the live bottom.
    pub fn viewport_top(&self) -> usize {
        self.grid.viewport_top()
    }

    /// Whether the viewport is away from the live bottom.
    pub fn is_scrolled_back(&self) -> bool {
        self.grid.is_scrolled_back()
    }

    /// Moves the viewport. Whether it moved. Positive is **towards older** output.
    pub fn scroll_by(&mut self, lines: i64) -> bool {
        self.grid.scroll_by(lines)
    }

    /// Brings the viewport home, as a keystroke does.
    pub fn scroll_to_bottom(&mut self) -> bool {
        self.grid.scroll_to_bottom()
    }

    /// What a pushed line does to the viewport.
    pub fn output_scroll(&self) -> OutputScroll {
        self.grid.output_scroll()
    }

    /// Whether new output follows the bottom or holds the reader's place.
    ///
    /// Forwarded for the same reason every viewport method here is: the parser and the grid are
    /// two views of one buffer, and a second copy of this rule is a second place for them to
    /// disagree about whether a person is reading.
    pub fn set_output_scroll(&mut self, mode: OutputScroll) {
        self.grid.set_output_scroll(mode);
    }

    /// Lines that arrived since the view left the bottom. `0` at the bottom.
    pub fn unseen_lines(&self) -> usize {
        self.grid.unseen_lines()
    }

    /// The text of the row visible at `row`, reading **through** the viewport.
    pub fn viewport_row_text(&self, row: u16) -> String {
        self.grid.viewport_row_text(row)
    }

    /// The text of the live row at `row`, ignoring the viewport.
    pub fn row_text(&self, row: u16) -> String {
        self.grid.row_text(row)
    }

    /// Throws the scrollback away and reports how many lines went.
    ///
    /// Forwarded rather than reimplemented: the parser and the grid are two views of
    /// one buffer, and a second `VecDeque::clear` here would be a second place for
    /// them to disagree about what "the scrollback" is.
    pub fn clear_scrollback(&mut self) -> usize {
        self.grid.clear_scrollback()
    }

    /// The scroll region, 0-based and inclusive.
    pub fn scroll_region(&self) -> (usize, usize) {
        self.grid.scroll_region()
    }

    /// Changes the dimensions and returns what the reflow did.
    pub fn resize(&mut self, cols: u16, rows: u16) -> ReflowReport {
        self.grid.resize(cols, rows)
    }

    /// Re-lays the **history** at the terminal's width, in pieces that fit in
    /// the terminal's own budget (`terminal.reflow_budget_ms`).
    ///
    /// The window calls this once per frame: the screen is re-laid at once
    /// when the window is resized, and the history — a million lines — is
    /// re-laid in pieces, so that the window keeps drawing.
    ///
    /// The re-lay is **resumable** and the history's **text is correct at
    /// every step**: the rows that have been re-laid are at the new width and
    /// the rows that have not are at the old one, and both hold the same
    /// text.
    pub fn relay_scrollback(&mut self) -> crate::scrollback::ReflowProgress {
        let cols = self.grid.cols();
        let budget = self.limits.reflow_budget_ms;
        self.grid.relay_scrollback(cols, budget)
    }

    /// Whether a width change re-lays the rows or truncates them.
    ///
    /// The schema's `terminal.reflow`.
    pub fn set_reflow_enabled(&mut self, enabled: bool) {
        self.grid.set_reflow_enabled(enabled);
    }

    /// The title from `OSC 0` / `OSC 2`.
    pub fn title(&self) -> &str {
        &self.grid.title
    }

    /// The working directory the program reported (`OSC 7`).
    ///
    /// `None` until a program sends one — and a session that never sends one
    /// shows what it showed before, which is nothing.
    pub fn cwd(&self) -> Option<&crate::cwd::Cwd> {
        self.grid.cwd()
    }

    /// Sets the working directory, as a program's `OSC 7` would.
    ///
    /// ## Why the setter is here
    ///
    /// Because the **browser** reads the working directory of the terminal it
    /// is beside, and a test of that rule must be able to put a directory
    /// into the grid without a program that prints one. The grid already had
    /// the setter; this is the terminal's door to it.
    pub fn set_cwd(&mut self, cwd: Option<crate::cwd::Cwd>) {
        self.grid.set_cwd(cwd);
    }

    /// The links a program has opened (`OSC 8`), and the table they live in.
    pub fn links(&self) -> &crate::hyperlink::HyperlinkTable {
        self.grid.links()
    }

    /// The inline images parsed out of the escape stream, oldest first.
    ///
    /// `Vec` and not a method that drains it: a window **draws** these every frame, and a
    /// `take` would mean a re-parse per frame or a clone. `image_placements()` is for the
    /// rare case where the list is genuinely consumed.
    pub fn images(&self) -> &[crate::image::ImagePlacement] {
        &self.images
    }

    /// Empties and returns the images, for a caller that is about to clear them.
    pub fn take_images(&mut self) -> Vec<crate::image::ImagePlacement> {
        std::mem::take(&mut self.images)
    }

    /// Why the last inline image was **not** read, when it was an image and
    /// the person had switched its protocol off (`images.protocols`).
    ///
    /// `None` when there was nothing to say. It is a **sentence**, not a code:
    /// it goes in the status strip, and a strip that says "error 3" is a strip
    /// nobody can read.
    pub fn take_image_refusal(&mut self) -> Option<String> {
        self.image_refusal.take()
    }

    /// Sets the ceiling on one image's payload, from `images.max_decode_bytes`. **Not**
    /// `terminal.max_inline_image_kb`  <!-- named-keys: absent -->, which three doc comments in
    /// this crate used to name and which is not a key in the schema.
    ///
    /// A builder and not a constructor argument because `Terminal::new` is called from
    /// several places and a sixth positional argument is how a default ends up in two files.
    #[must_use]
    pub fn with_max_inline_image_bytes(mut self, bytes: usize) -> Self {
        self.limits.inline_image_bytes = bytes;
        self
    }

    /// Queues a reply for the server — the answer to a question the program
    /// asked.
    ///
    /// It is the same channel the `DSR` answers go through, because it is the
    /// same thing: bytes the **terminal** owes the **program**. The answer to
    /// an `OSC 52` read is one of them — the clipboard's text, base64-encoded,
    /// in an `OSC 52 ; c ; …` sequence.
    pub fn push_reply(&mut self, bytes: Vec<u8>) {
        self.replies.push(bytes);
    }

    /// Takes and empties the `OSC 52` requests a program made.
    ///
    /// The requests are **queued** rather than answered because the answer
    /// needs the clipboard — which the engine does not have — and the
    /// person's confirmation, which the engine must not ask for. The window
    /// takes them and decides.
    pub fn take_osc52_requests(&mut self) -> Vec<crate::osc52::Osc52Request> {
        std::mem::take(&mut self.osc52_requests)
    }

    /// Takes and empties the replies the terminal has to return to the server.
    ///
    /// `Terminal` does not own an output channel — writing back is the
    /// transport's business. So the replies are **collected** here and the caller
    /// takes them and sends them; the alternative — writing into `&mut dyn Write`
    /// inside `print` — would make `Terminal` unusable from golden VT sequence
    /// tests without an open channel.
    pub fn take_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.replies)
    }

    /// The size of **one cell** in pixels, handed over by the window.
    ///
    /// It is what the answer to `CSI 14 t` — the size of the text area **in
    /// pixels** — is made of. The window knows the number (the renderer
    /// measures the face); the engine does not, and a terminal that answered
    /// with a made-up cell size would let a program draw its gauges for a
    /// screen this terminal does not have.
    ///
    /// So the answer is given **only** when the number is known, and a
    /// program that asked before the window had measured is not answered at
    /// all — which is the same answer a terminal that does not implement the
    /// query gives.
    pub fn set_cell_pixels(&mut self, width: u16, height: u16) {
        self.cell_pixels = Some((width, height));
    }

    /// `CSI Ps t` — the **window queries** (xterm's `ctlseqs`, "Window manipulation").
    ///
    /// A program asks the terminal how big it is, and the answer is the only
    /// way a full-screen program can draw a layout that fits. `htop` asks
    /// (`CSI 18 t` and `CSI 14 t`), and a terminal that does not answer makes
    /// the program fall back to its environment — and the layout it then draws
    /// is for a screen that is not this one.
    ///
    /// ## The two that are answered
    ///
    /// | Query | Question | Answer |
    /// |-------|----------|--------|
    /// | `CSI 18 t` | the window's size **in characters** | `CSI 8 ; rows ; cols t` |
    /// | `CSI 14 t` | the text area's size **in pixels** | `CSI 4 ; height ; width t` |
    ///
    /// `CSI 18 t` is answered with the **grid's** size, which is the size the
    /// program is drawing into — the same rows and columns the caller built
    /// this terminal with.
    ///
    /// `CSI 14 t` is answered **only** when the cell's size in pixels is known
    /// ([`Terminal::set_cell_pixels`]): a made-up cell size would produce a
    /// made-up answer, and a program that draws its gauges for the wrong
    /// number of pixels is worse off than a program that is told nothing and
    /// falls back to the character size it already asked for.
    ///
    /// "Unknown is ignored".
    fn window_query(&mut self, n: u16) {
        match n {
            18 => {
                let (rows, cols) = (self.grid.rows(), self.grid.cols());
                self.replies
                    .push(format!("\x1b[8;{rows};{cols}t").into_bytes());
            }
            14 => {
                let Some((cell_w, cell_h)) = self.cell_pixels else {
                    return;
                };
                let (rows, cols) = (self.grid.rows() as u32, self.grid.cols() as u32);
                let height = rows * cell_h as u32;
                let width = cols * cell_w as u32;
                self.replies
                    .push(format!("\x1b[4;{height};{width}t").into_bytes());
            }
            _ => {}
        }
    }

    /// `CSI Ps c` — the **Device Attributes** queries.
    ///
    /// A program asks "who are you" before it draws, and a terminal that does
    /// not answer leaves the program waiting: `vim`, `tmux` and `tput` all
    /// ask, and the answer decides which capability set they use. The reply
    /// goes back through the **same** queue as every other reply
    /// ([`Terminal::take_replies`]), so the window writes it to the program
    /// without knowing what it is.
    ///
    /// | Request | Question | Answer |
    /// |---------|----------|--------|
    /// | `CSI Ps c` | the **primary** DA — what the terminal *is* | `CSI ? 62 ; 1 ; 2 ; 6 ; 22 c` |
    /// | `CSI > Ps c` | the **secondary** DA — the terminal's identification code | `CSI > 1 ; 1 ; 0 c` |
    /// | `CSI = Ps c` | the **tertiary** DA — the terminal *unit* id | **not answered** |
    ///
    /// ## The primary answer, number by number
    ///
    /// `ctlseqs` gives the VT220 class answer as `CSI ? 6 2 ; Ps c` ("VT220") and says what the
    /// `Ps` numbers mean:
    ///
    /// * `62` — the **VT220** class: the terminal understands the VT200-series
    ///   controls it claims.
    /// * `1` — "**132-columns**". The grid takes the width the window gives
    ///   it, 132 columns included; nothing in the engine caps it at 80.
    /// * `2` — "**Printer**". A member of the VT220 answer set rather than a feature Emuterra
    ///   implements: the product has no print path of its own, so the bit names the class and not a
    ///   thing the product can do.
    /// * `6` — "**Selective erase**". `CSI ? J` and `CSI ? K` erase only the
    ///   unprotected cells (`DECSED`/`DECSEL`).
    /// * `22` — "**ANSI color, e.g. VT525**". SGR colour, the 256-colour
    ///   palette and the OSC palette queries are all implemented.
    ///
    /// **Sixel (`4`) is not claimed**: sixel is not implemented, and a terminal that claims a
    /// graphics protocol it does not have is worse off than one that says nothing.
    ///
    /// ## The secondary answer
    ///
    /// `ctlseqs` gives the form `CSI > Pp ; Pv ; Pc c`, where `Pp` is the
    /// terminal type (`1` is "VT220"), `Pv` is the firmware version and `Pc`
    /// is the ROM cartridge registration number, "always zero" in a DEC
    /// terminal. Emuterra has no firmware and no ROM, so `Pv` is the terminal
    /// core's own version counter ([`SECONDARY_DA_VERSION`]) and `Pc` is zero.
    ///
    /// ## The tertiary DA is **not** answered
    ///
    /// `CSI = Ps c` asks for the **terminal unit id** — a VT400 feature that `ctlseqs` describes as
    /// a `DECRPTUI` response, with "zeros for the site code and serial number" in xterm's answer.
    /// Emuterra has no unit identity to report (no site code, no serial number), and the page does
    /// not give the response's payload format, so writing one would be inventing a protocol. A
    /// query a terminal does not answer is legal. "unknown is ignored" — and a program that asks it
    /// falls back the way it falls back for a terminal that has no unit id.
    ///
    /// ## The answer does not depend on what the terminal knows
    ///
    /// The bytes are a constant: the identity a program is told is the
    /// identity the terminal has, whatever the window has measured and
    /// whatever the session has drawn. A query that arrives before the
    /// terminal knows its cell size gets the **same** answer as one that
    /// arrives after — the answer never waits for a measurement it does not
    /// need, and it never changes under the program that asked.
    fn device_attributes(&mut self, intermediates: &[u8]) {
        // `CSI > Ps c` — the **secondary** DA. The `>` is an **intermediate**
        // byte, so it arrives in the intermediate buffer and not in the
        // parameters (`vte` collects 0x3C–0x3F there).
        if intermediates.contains(&b'>') {
            let reply = format!("\x1b[>1;{SECONDARY_DA_VERSION};0c");
            self.replies.push(reply.into_bytes());
            return;
        }
        // `CSI = Ps c` — the **tertiary** DA: deliberately not answered, and
        // the reason is in this method's own documentation.
        if intermediates.contains(&b'=') {
            return;
        }
        // `CSI Ps c` — the **primary** DA. The private marker (`CSI ? c`) is
        // answered with the same answer, because it is the same question with
        // a mark on it, and the reply carries the mark itself.
        self.replies.push(PRIMARY_DA_REPLY.to_vec());
    }

    /// `OSC 52 ; <selection> ; <base64> ST` — the clipboard from the other end.
    ///
    /// ## The cap is applied to the **ENCODED** length, before the decoding
    ///
    /// A server that sends a hundred megabytes of base64 must not be able to
    /// make the terminal decode a hundred megabytes of text to find out that
    /// the text was too long.
    ///
    /// So the length is measured on the **encoded** bytes — the ones already
    /// in the terminal's hands — and the decode happens **after** the check.
    /// The test that proves it counts the decodes (see
    /// [`crate::osc52::decode_calls`]).
    ///
    /// ## The generic sequence bound does **not** apply here
    ///
    /// `terminal.max_sequence_len` (4 KiB) is the bound for a sequence this
    /// terminal does **not** understand. A clipboard write of five kilobytes is
    /// ordinary, and a four-kilobyte bound would drop it before this arm was
    /// ever reached.
    ///
    /// ## What is handed over, and what is not
    ///
    /// The request is **queued**, not answered: the answer depends on the
    /// clipboard, which the engine does not have, and on the person's
    /// confirmation, which the engine must not ask for. The window takes the
    /// requests and decides.
    fn osc_clipboard(&mut self, params: &[&[u8]]) {
        // `params[0]` is the number (`52`), `params[1]` the selection and
        // `params[2..]` the payload. The payload is base64, which holds no
        // `;`, so `vte` splits it into one part — but the parts are joined
        // anyway, because a sender that splits its payload across `;` is
        // wrong in a way the join makes harmless.
        let Some(selection) = params.get(1) else {
            return;
        };
        let selection = crate::osc52::Osc52Selection::of(selection);
        let payload = join_params(&params[2..]);
        // A selection this terminal does not have is **ignored** — and it is
        // ignored *here*, so that the window is not told about a request that
        // was never going to be answered.
        if selection == crate::osc52::Osc52Selection::Other {
            return;
        }
        // A **read** request: `OSC 52 ; ? ST` (the selection is the question)
        // or `OSC 52 ; c ; ? ST` (the payload is). Both are the program asking
        // the terminal for the clipboard's text back.
        //
        // The answer always goes back under the **`c`** selection, whatever
        // was asked for: this terminal keeps **one** clipboard, and a read of
        // the primary selection is answered with the same text a read of the
        // clipboard is.
        if selection == crate::osc52::Osc52Selection::Read || payload.trim() == "?" {
            self.push_osc52_request(crate::osc52::Osc52Request::read());
            return;
        }
        // **The cap, before the decode.** The length is of the *encoded*
        // bytes, so the measurement needs no decoding at all.
        let encoded_len = payload.len();
        let data = if encoded_len > self.osc52_max_bytes {
            // Over the cap: the payload is **not decoded**, and the request
            // says so by carrying no data and the length that was refused.
            None
        } else {
            crate::osc52::decode_payload(&payload)
        };
        self.push_osc52_request(crate::osc52::Osc52Request {
            selection,
            payload_len: encoded_len,
            data,
        });
    }

    /// Queues an `OSC 52` request, **bounded**.
    ///
    /// The queue is bounded because the requests come from the remote end: a
    /// server that sends a million of them must not be able to make the
    /// terminal grow without a limit. The **oldest** request is dropped when
    /// the queue is full, because a newer one is the one the program is
    /// waiting for.
    fn push_osc52_request(&mut self, request: crate::osc52::Osc52Request) {
        if self.osc52_requests.len() >= crate::osc52::MAX_PENDING_REQUESTS {
            self.osc52_requests.remove(0);
        }
        self.osc52_requests.push(request);
    }

    /// Records an image, or **drops it and carries on**.
    ///
    /// A malformed image sequence is normal — half the programs that send them send a
    /// truncated one, and a hostile one is a `cat` away — and the policy is that neither
    /// takes the session down. So a `Err` is dropped here, and `unhook`/`osc_dispatch` go
    /// on to the next sequence as if it had never arrived.
    ///
    /// ## Why there is no counter of the failures
    ///
    /// Because there is nowhere to show one without a second channel, and a counter nobody
    /// reads is a number that decays in value until it is zero.
    fn take_image(
        &mut self,
        parsed: Result<crate::image::ImagePlacement, crate::image::ImageError>,
    ) {
        let mut placement = match parsed {
            Ok(placement) => placement,
            Err(error) => {
                // A protocol that is **switched off** is a setting the person
                // wrote, and it is said: a picture that silently does not
                // arrive is a picture nobody can explain. The other failures
                // stay silent, as they always were — a malformed sequence from
                // the far end is not the person's business.
                if matches!(error, crate::image::ImageError::ProtocolsDisabled { .. }) {
                    self.image_refusal = Some(error.reason());
                }
                return;
            }
        };
        // Anchored where the cursor is **now**: iTerm2 and kitty both put the picture
        // at the cursor's cell, and it then scrolls with its rows.
        if placement.action != crate::image::ImageAction::Query && placement.line.is_none() {
            let cursor = self.grid.cursor();
            let row = placement.row.unwrap_or(cursor.row);
            placement.col.get_or_insert(cursor.col);
            placement.row.get_or_insert(cursor.row);
            placement.line = Some(self.grid.scrolled_total() + u64::from(row));
        }
        let advance = placement.cursor;
        let anchor_col = placement.col.unwrap_or(0);
        let footprint = (advance != crate::image::ImageCursor::Stay
            && placement.action != crate::image::ImageAction::Query)
            .then(|| {
                let bytes = match &placement.payload {
                    crate::image::ImagePayload::Raw(b) => Some(b.clone()),
                    crate::image::ImagePayload::Base64 { text, .. } => {
                        crate::image::decode_base64(text).ok()
                    }
                };
                let px = bytes.as_deref().and_then(crate::image::peek_pixel_size);
                let cell = self
                    .cell_pixels
                    .map_or((8.0, 16.0), |(w, h)| (f32::from(w), f32::from(h)));
                let cols = self.grid.cols();
                placement.footprint(px, cell, cols.saturating_sub(anchor_col))
            });
        // **Bounded**: a pane the window is not drawing is never drained, so the
        // oldest placements go when the count or byte budget is reached and the
        // newest placement still wins (CODE-B-6). The byte cap is never below
        // one full inline-image payload, so a single accepted image always fits.
        let bytes = image_payload_bytes(&placement.payload);
        let byte_cap = MAX_PENDING_IMAGE_BYTES.max(self.limits.inline_image_bytes);
        let mut total: usize = self
            .images
            .iter()
            .map(|p| image_payload_bytes(&p.payload))
            .sum();
        while !self.images.is_empty()
            && (self.images.len() >= MAX_PENDING_IMAGE_PLACEMENTS
                || total.saturating_add(bytes) > byte_cap)
        {
            let dropped = self.images.remove(0);
            total = total.saturating_sub(image_payload_bytes(&dropped.payload));
        }
        self.images.push(placement);
        // After the picture the cursor leaves its rows (iTerm2/kitty): a following `echo`
        // starts below the image instead of over it.
        if let Some((cols, rows)) = footprint {
            let grid_rows = self.grid.rows();
            let rows = rows.min(grid_rows.saturating_sub(1)).max(1);
            for _ in 0..rows {
                self.grid.index();
            }
            let col = match advance {
                crate::image::ImageCursor::BelowAfter => {
                    let grid_cols = self.grid.cols();
                    anchor_col
                        .saturating_add(cols)
                        .min(grid_cols.saturating_sub(1))
                }
                _ => anchor_col,
            };
            let here = self.grid.cursor().col;
            self.grid.move_relative(0, i32::from(col) - i32::from(here));
        }
    }
}

// ------------------------------------------------------------------ helpers ----

/// `vte::Params` → vector of the individual values (subparameters are dropped).
fn flat_params(p: &Params) -> Vec<u16> {
    p.iter().map(|s| s.first().copied().unwrap_or(0)).collect()
}

/// `vte::Params` → vector with subparameters, for `SGR 4:3`.
fn params_with_subparams(p: &Params) -> Vec<Vec<u16>> {
    p.iter().map(|s| s.to_vec()).collect()
}

/// A parameter with a default. Zero means "not sent", so it is turned into
/// `default`.
fn param_or(p: &[u16], i: usize, default: u16) -> u16 {
    match p.get(i) {
        None | Some(0) => default,
        Some(&v) => v,
    }
}

impl Terminal {
    fn sgr_reset(&mut self) {
        let mut st = self.grid.style();
        st.0 = CellAttrs::NONE;
        st.1 = Color::Default;
        st.2 = Color::Default;
        st.3 = Color::Default;
        self.grid.set_style(st.0, st.1, st.2, st.3);
    }

    // `style()` is `(attrs, fg, bg, ul)`. An earlier version passed `(attrs,
    // new, fg, bg)` here — the old foreground went into the **background**
    // and the old background into the underline colour — so every `ESC[3xm
    // … ESC[39m` left a coloured block on the next cell.
    // `tests/sgr_colours.rs` holds it.
    fn set_fg(&mut self, c: Color) {
        let st = self.grid.style();
        self.grid.set_style(st.0, c, st.2, st.3);
    }

    fn set_bg(&mut self, c: Color) {
        let st = self.grid.style();
        self.grid.set_style(st.0, st.1, c, st.3);
    }

    fn set_ul(&mut self, c: Color) {
        let st = self.grid.style();
        self.grid.set_style(st.0, st.1, st.2, c);
    }

    fn set_attrs(&mut self, f: impl FnOnce(&mut CellAttrs)) {
        let mut a = self.grid.style().0;
        f(&mut a);
        let st = self.grid.style();
        self.grid.set_style(a, st.1, st.2, st.3);
    }

    /// Reads `38`/`48`/`58` and skips the consumed subparameters.
    ///
    /// Returns `None` for `38` without enough data: an incomplete colour is
    /// unknown and is ignored, not a reason to skip the next parameter as
    /// well.
    fn read_color(&mut self, params: &[Vec<u16>], i: usize) -> Option<(Color, usize)> {
        let kind = *params.get(i + 1)?.first()?;
        match kind {
            5 => {
                let n = *params.get(i + 2)?.first()?;
                Some((Color::Indexed(n.min(255) as u8), 2))
            }
            2 => {
                let r = *params.get(i + 2)?.first()?;
                let g = *params.get(i + 3)?.first()?;
                let b = *params.get(i + 4)?.first()?;
                Some((
                    Color::Rgb(r.min(255) as u8, g.min(255) as u8, b.min(255) as u8),
                    4,
                ))
            }
            _ => Some((Color::Default, 1)),
        }
    }

    fn sgr(&mut self, params: &[Vec<u16>]) {
        if params.is_empty() {
            self.sgr_reset();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            let p = &params[i];
            let n = p.first().copied().unwrap_or(0);
            match n {
                0 => self.sgr_reset(),
                1 => self.set_attrs(|a| a.set_bold(true)),
                2 => self.set_attrs(|a| a.set_dim(true)),
                3 => self.set_attrs(|a| a.set_italic(true)),
                4 => {
                    let style = p.get(1).copied().unwrap_or(1);
                    let u = match style {
                        0 => Underline::None,
                        2 => Underline::Double,
                        3 => Underline::Curly,
                        _ => Underline::Single,
                    };
                    let u = match (self.underlines, u) {
                        (UnderlinePolicy::None, _) => Underline::None,
                        (UnderlinePolicy::Distinct, Underline::Single) => Underline::None,
                        _ => u,
                    };
                    self.set_attrs(|a| a.set_underline(u));
                }
                5 => self.set_attrs(|a| a.set_blink(true)),
                7 => self.set_attrs(|a| a.set_inverse(true)),
                8 => self.set_attrs(|a| a.set_invisible(true)),
                9 => self.set_attrs(|a| a.set_strike(true)),
                21 => self.set_attrs(|a| a.set_double_box(true)),
                22 => self.set_attrs(|a| {
                    a.set_bold(false);
                    a.set_dim(false);
                }),
                23 => self.set_attrs(|a| a.set_italic(false)),
                24 => self.set_attrs(|a| a.set_underline(Underline::None)),
                25 => self.set_attrs(|a| a.set_blink(false)),
                27 => self.set_attrs(|a| a.set_inverse(false)),
                28 => self.set_attrs(|a| a.set_invisible(false)),
                29 => self.set_attrs(|a| a.set_strike(false)),
                30..=37 => self.set_fg(Color::Indexed((n - 30) as u8)),
                38 => {
                    if let Some((color, consumed)) = self.read_color(params, i) {
                        self.set_fg(color);
                        i += consumed;
                    }
                }
                39 => self.set_fg(Color::Default),
                40..=47 => self.set_bg(Color::Indexed((n - 40) as u8)),
                48 => {
                    if let Some((color, consumed)) = self.read_color(params, i) {
                        self.set_bg(color);
                        i += consumed;
                    }
                }
                49 => self.set_bg(Color::Default),
                53 => self.set_attrs(|a| a.set_overline(true)),
                55 => self.set_attrs(|a| a.set_overline(false)),
                58 => {
                    if let Some((color, consumed)) = self.read_color(params, i) {
                        self.set_ul(color);
                        i += consumed;
                    }
                }
                59 => self.set_ul(Color::Default),
                90..=97 => self.set_fg(Color::Indexed((n - 90 + 8) as u8)),
                100..=107 => self.set_bg(Color::Indexed((n - 100 + 8) as u8)),
                // **Everything else is ignored**, it does not carry over to the
                // next parameter. An implementation that turns an unknown value
                // into "set bit 7" would bring `ESC[38;5;7;99m` down to the
                // inverse colour.
                _ => {}
            }
            i += 1;
        }
    }

    /// Applies a mode, by the **mode** and not by the number.
    ///
    /// The number was looked up in [`crate::modes::MODES`] first, so a mode
    /// this terminal does not know never reaches this function, and a mode it
    /// does know cannot be answered about by `DECRQM` without being settable
    /// here. That is the whole point of the table.
    fn apply_mode(&mut self, mode: crate::modes::Mode, on: bool) {
        use crate::modes::{Mode, MouseEncoding, MouseTracking};
        match mode {
            Mode::Unknown => {}
            Mode::Insert => self.grid.modes_mut().insert = on,
            Mode::Newline => self.grid.modes_mut().newline = on,
            Mode::CursorKeys => self.grid.modes_mut().cursor_keys = on,
            Mode::ReverseVideo => {
                if self.grid.modes().reverse_video != on {
                    self.grid.modes_mut().reverse_video = on;
                    self.grid.mark_full();
                }
            }
            Mode::Origin => self.grid.modes_mut().origin = on,
            Mode::Autowrap => self.grid.modes_mut().autowrap = on,
            // The mouse **tracking** modes are one value: asking for one
            // replaces the others, and resetting any of them stops the
            // reporting. That is the difference between a `MouseTracking` and
            // four flags, and it is why the field is an enum.
            Mode::MouseLegacy => {
                self.grid.modes_mut().mouse_tracking = if on {
                    MouseTracking::X10
                } else {
                    MouseTracking::Off
                }
            }
            // `12` is the **server-side cursor blink**, and `25` is `DECTCEM`,
            // the cursor's visibility. They used to be one arm (`12 | 25 =>
            // cursor_visible`), which made them one mode: a program that hid
            // the cursor also stopped the blink, and a program that asked for
            // the blink made the cursor visible.
            Mode::ServerBlink => self.grid.modes_mut().cursor_blink = on,
            Mode::CursorVisible => self.grid.modes_mut().cursor_visible = on,
            Mode::ReverseWrap => self.grid.modes_mut().reverse_wrap = on,
            Mode::AltScreen => self.grid.set_alt_screen(on, false, false),
            Mode::MouseNormal => {
                self.grid.modes_mut().mouse_tracking = if on {
                    MouseTracking::Normal
                } else {
                    MouseTracking::Off
                }
            }
            Mode::MouseButton => {
                self.grid.modes_mut().mouse_tracking = if on {
                    MouseTracking::Button
                } else {
                    MouseTracking::Off
                }
            }
            Mode::MouseAny => {
                self.grid.modes_mut().mouse_tracking = if on {
                    MouseTracking::Any
                } else {
                    MouseTracking::Off
                }
            }
            Mode::FocusEvents => self.grid.modes_mut().focus_events = on,
            // The mouse **encodings** are independent: a program may ask for
            // `1006` and `1016` at once, and the precedence is resolved when
            // the report is written, not here.
            Mode::MouseUtf8 => {
                let m = self.grid.modes_mut();
                let cur = m.mouse_encoding;
                m.mouse_encoding = if on {
                    cur.with(MouseEncoding::UTF8)
                } else {
                    cur.without(MouseEncoding::UTF8)
                };
            }
            Mode::MouseSgr => {
                let m = self.grid.modes_mut();
                let cur = m.mouse_encoding;
                m.mouse_encoding = if on {
                    cur.with(MouseEncoding::SGR)
                } else {
                    cur.without(MouseEncoding::SGR)
                };
            }
            Mode::MouseUrxvt => {
                let m = self.grid.modes_mut();
                let cur = m.mouse_encoding;
                m.mouse_encoding = if on {
                    cur.with(MouseEncoding::URXVT)
                } else {
                    cur.without(MouseEncoding::URXVT)
                };
            }
            Mode::MouseSgrPixel => {
                let m = self.grid.modes_mut();
                let cur = m.mouse_encoding;
                m.mouse_encoding = if on {
                    cur.with(MouseEncoding::SGR_PIXEL)
                } else {
                    cur.without(MouseEncoding::SGR_PIXEL)
                };
            }
            Mode::AltScroll => self.grid.modes_mut().alt_scroll = on,
            // `1047` is xterm's *"Use Alternate Screen Buffer, clearing it
            // first"* — the **entry** clears the buffer, and so does the exit
            // (*"Use Normal Screen Buffer, clearing the screen first"*).
            // An earlier version cleared it only on the way out, which left a
            // program that entered the alternate screen a second time
            // looking at the drawing of its first visit.
            Mode::AltScreenReset => self.grid.set_alt_screen(on, true, true),
            // `1048` is an **action**: set saves the cursor, reset restores it.
            Mode::SaveCursor => {
                if on {
                    self.grid.save_cursor();
                } else {
                    self.grid.restore_cursor();
                }
            }
            Mode::AltScreenSaveCursor => {
                if on {
                    self.grid.save_cursor();
                    self.grid.set_alt_screen(true, true, true);
                } else {
                    // Without the screen to leave there is nothing to restore,
                    // and a stray reset must not send the cursor home.
                    if self.grid.modes().alt_screen {
                        self.grid.set_alt_screen(false, false, true);
                        self.grid.restore_cursor();
                    }
                }
            }
            Mode::BracketedPaste => self.grid.modes_mut().bracketed_paste = on,
            Mode::SyncOutput => {
                self.grid.modes_mut().sync_output = on;
                // The frame that is held is the one **now** — the screen as it
                // was before the program's redraw — and it is held until the
                // mode is reset or the hold times out.
                if on {
                    self.sync_frame = Some(Snapshot::of(&self.grid));
                    self.sync_started = Some(std::time::Instant::now());
                } else {
                    self.sync_frame = None;
                    self.sync_started = None;
                }
            }
            Mode::GraphemeClustering => self.grid.modes_mut().grapheme_clustering = on,
        }
    }

    /// Sets or resets a mode, by the number a program sent.
    ///
    /// **Unknown is ignored**: a number this terminal does not know changes
    /// nothing and is not answered by `DECRQM` either.
    fn set_mode(&mut self, private_mode: bool, n: u16, on: bool) {
        let mode = crate::modes::mode_of(private_mode, n);
        if mode == crate::modes::Mode::Unknown {
            return;
        }
        if mode == crate::modes::Mode::GraphemeClustering && !self.limits.grapheme_clustering {
            // The terminal does not do this, so it must not change it either:
            // a mode it answers "not recognized" about cannot be set.
            return;
        }
        self.apply_mode(mode, on);
    }

    /// The answer to `CSI ? Ps $ p` (`DECRQM`).
    ///
    /// The reply is `CSI ? Ps ; Pm $ y` for a private mode and `CSI Ps ; Pm $ y`
    /// for an ANSI one, where `Pm` is xterm's value: `0` not recognized, `1`
    /// set, `2` reset, `3` permanently set, `4` permanently reset.
    fn decrqm(&mut self, private: bool, number: u16) {
        let mode = crate::modes::mode_of(private, number);
        let state =
            if mode == crate::modes::Mode::GraphemeClustering && !self.limits.grapheme_clustering {
                // Not implemented, so not claimed: the answer is `0`, the same as
                // for a number the terminal has never heard of.
                crate::modes::ModeState::Unknown
            } else {
                crate::modes::mode_state(self.grid.modes(), mode)
            };
        let reply = if private {
            format!("\x1b[?{number};{}$y", state.value())
        } else {
            format!("\x1b[{number};{}$y", state.value())
        };
        self.replies.push(reply.into_bytes());
    }

    // ------------------------------------------------------------ the palette ----

    /// The three colours a program may set beside the 256 indexed ones.
    fn default_colour(&self, which: DefaultColour) -> Rgb {
        let p = self.grid.palette();
        match which {
            DefaultColour::Fg => p.fg(),
            DefaultColour::Bg => p.bg(),
            DefaultColour::Cursor => p.cursor(),
        }
    }

    fn set_default_colour(&mut self, which: DefaultColour, colour: Rgb) {
        let changed = {
            let p = self.grid.palette_mut();
            let changed = match which {
                DefaultColour::Fg => p.fg() != colour,
                DefaultColour::Bg => p.bg() != colour,
                DefaultColour::Cursor => p.cursor() != colour,
            };
            if changed {
                match which {
                    DefaultColour::Fg => p.set_fg(colour),
                    DefaultColour::Bg => p.set_bg(colour),
                    DefaultColour::Cursor => p.set_cursor(colour),
                }
            }
            changed
        };
        if changed {
            self.grid.mark_full();
        }
    }

    /// Restores one of the three default colours from the **configured**
    /// palette (`OSC 110`, `OSC 111`, `OSC 112`).
    fn reset_default_colour(&mut self, which: DefaultColour) {
        let colour = match which {
            DefaultColour::Fg => self.configured_palette.fg(),
            DefaultColour::Bg => self.configured_palette.bg(),
            DefaultColour::Cursor => self.configured_palette.cursor(),
        };
        self.set_default_colour(which, colour);
    }

    /// `OSC 4` — set or query the indexed colours.
    ///
    /// The parameters are **pairs**: an index and a specification, then the
    /// next index and the next specification. A trailing index with no
    /// specification is ignored, because half a pair is not a colour.
    fn osc_palette(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let rest = &params[1..];
        let mut i = 0;
        while i + 1 < rest.len() {
            let Some(index) = parse_index(rest[i]) else {
                i += 2;
                continue;
            };
            let spec = text_of(rest[i + 1]);
            if spec.trim() == "?" {
                if self.osc_colors.allows_query() {
                    let colour = self.grid.palette().get(index);
                    self.replies.push(osc_reply(
                        "4",
                        &format!("{index};{}", crate::palette::format_colour_spec(colour)),
                        bell_terminated,
                    ));
                }
            } else if self.osc_colors.allows_set() {
                // A specification this build cannot read is **ignored**: the
                // entry keeps the colour it had. A partial application — the
                // red channel of a broken `rgb:` — is not a thing that can
                // happen, because the colour is parsed whole or not at all.
                if let Some(colour) = crate::palette::parse_colour_spec(&spec) {
                    if self.grid.palette().get(index) != colour {
                        self.grid.palette_mut().set(index, colour);
                        self.grid.mark_full();
                    }
                }
            }
            i += 2;
        }
    }

    /// `OSC 10`, `OSC 11`, `OSC 12` — set or query one of the three default
    /// colours.
    fn osc_default_colour(
        &mut self,
        which: DefaultColour,
        code: &str,
        params: &[&[u8]],
        bell_terminated: bool,
    ) {
        let Some(spec) = params.get(1) else {
            return;
        };
        let spec = text_of(spec);
        if spec.trim() == "?" {
            if self.osc_colors.allows_query() {
                let colour = self.default_colour(which);
                self.replies.push(osc_reply(
                    code,
                    &crate::palette::format_colour_spec(colour),
                    bell_terminated,
                ));
            }
        } else if self.osc_colors.allows_set() {
            if let Some(colour) = crate::palette::parse_colour_spec(&spec) {
                self.set_default_colour(which, colour);
            }
        }
    }

    /// `OSC 104` — restore the indexed colours from the **configured** palette.
    ///
    /// With no index every entry is restored; with an index, that one is. The
    /// target is the palette this session was built with and **not** the xterm
    /// default: a terminal that reset to the xterm default would throw away
    /// the person's palette, which is the one thing `OSC 104` is not for.
    fn osc_reset_palette(&mut self, params: &[&[u8]]) {
        if !self.osc_colors.allows_set() {
            return;
        }
        // **No index at all** means "every one of them"; an index that cannot be
        // read means *that one* is not restored and the rest are — it does not
        // mean "all of them", which is what a filter over the parsed indices
        // would have done.
        if params.len() < 2 {
            *self.grid.palette_mut() = self.configured_palette.clone();
            return;
        }
        let configured = self.configured_palette.clone();
        let palette = self.grid.palette_mut();
        for param in &params[1..] {
            if let Some(index) = parse_index(param) {
                palette.set(index, configured.get(index));
            }
        }
    }

    // ----------------------------------------------------------- hyperlinks ----

    /// `OSC 8 ; params ; URI ST` — a hyperlink, and `OSC 8 ; ; ST` — its end.
    ///
    /// ## The shape `vte` hands over
    ///
    /// `vte` splits the sequence at **every** `;`, so the three parts arrive
    /// as `params[0] = "8"`, `params[1] = the parameters` and `params[2..] =
    /// the URI, split at the `;`s inside it. The URI is therefore put back
    /// together — the same way the title is — because a URI may hold a `;`.
    ///
    /// The **parameters** are `key=value` pairs separated by **colons** (that
    /// is the shape of the sequence, and it is why the `;` belongs to the
    /// URI): `id=foo` names the link, and the same `id=` twice is the same
    /// link.
    fn osc_hyperlink(&mut self, params: &[&[u8]]) {
        if !self.hyperlinks {
            return;
        }
        let uri = join_params(&params[2..]);
        if uri.is_empty() {
            // `OSC 8 ; ; ST` — the link ends here.
            self.grid.close_link();
            return;
        }
        let id_param = params
            .get(1)
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .unwrap_or_default();
        self.grid.open_link(uri, id_param_of(&id_param));
    }

    /// `OSC 7 ; file://host/path ST` — the directory the program is in.
    ///
    /// The payload is **parsed**, never taken as a string: it comes from the
    /// remote end, and a path with a control character in it or a path of a
    /// megabyte is not a directory. See [`crate::cwd`].
    ///
    /// A payload that cannot be read changes **nothing**: the directory the
    /// program reported before is still the one it is in, and a program that
    /// sends nonsense does not empty the status bar.
    fn osc_cwd(&mut self, params: &[&[u8]]) {
        if !self.cwd_tracking {
            return;
        }
        let payload = join_params(&params[1..]);
        if let Some(cwd) = crate::cwd::parse_osc7(&payload) {
            self.grid.set_cwd(Some(cwd));
        }
    }

    /// `OSC 133 ; <letter> [; <status>] ST` — the shell's marks.
    ///
    /// ## The four letters
    ///
    /// * `A` — *"Sent just before start of shell prompt."*
    /// * `B` — *"Sent just after end of shell prompt, before the
    ///   user-entered command."*
    /// * `C` — *"Sent just before start of command output."*
    /// * `D ; <status>` — *"If this command is sent after
    ///   FTCS_COMMAND_EXECUTED, then it indicates the end of command
    ///   prompt… `[Ps]` is the command's exit status, a number in the range
    ///   0-255."*
    ///
    /// ## What is **not** here
    ///
    /// The status is only a number between `0` and `255`; anything else is
    /// read as **no status**, and a `D` without a status is a sequence of
    /// its own. And a letter that is none of the four changes nothing: the
    /// sequence is read and ignored.
    fn osc_shell_mark(&mut self, payload: &[&[u8]]) {
        let Some(letter) = payload.first() else {
            return;
        };
        let mark = match *letter {
            b"A" => ShellMark::Prompt,
            b"B" => ShellMark::CommandStart,
            b"C" => ShellMark::CommandOutput,
            b"D" => {
                let status = payload
                    .get(1)
                    .and_then(|p| std::str::from_utf8(p).ok())
                    .map(|s| s.trim())
                    .and_then(|s| s.parse::<i32>().ok())
                    .filter(|code| (0..=255).contains(code));
                ShellMark::CommandFinished(status)
            }
            _ => return,
        };
        self.grid.apply_shell_mark(mark);
    }
}

/// The parts of an `OSC` sequence, joined with the `;` that `vte` split them
/// on.
///
/// A title and a URI may both hold a `;`, and the split is `vte`'s — so the
/// parts are put back together here rather than taken as they arrived.
fn join_params(parts: &[&[u8]]) -> String {
    parts
        .iter()
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect::<Vec<_>>()
        .join(";")
}

/// The value of the `id=` parameter of an `OSC 8` sequence.
///
/// The parameters are `key=value` pairs separated by **colons**. The first
/// pair with the key `id` wins, and a sequence with no `id` at all has none.
fn id_param_of(params: &str) -> String {
    for pair in params.split(':') {
        if let Some((key, value)) = pair.split_once('=') {
            if key.eq_ignore_ascii_case("id") {
                return value.to_string();
            }
        }
    }
    String::new()
}

/// Which of the three default colours a sequence is about.
#[derive(Clone, Copy)]
enum DefaultColour {
    Fg,
    Bg,
    Cursor,
}

/// The terminator a reply uses: the **same** one the question used.
///
/// A program that asked with a BEL expects a BEL. The rule is the simple one —
/// the answer is terminated the way the question was — and it is a rule rather
/// than an accident because a program that reads the answer has to know where
/// it ends.
fn osc_terminator(bell_terminated: bool) -> &'static [u8] {
    if bell_terminated {
        b"\x07"
    } else {
        b"\x1b\\"
    }
}

/// An `OSC` reply: `ESC ] code ; body` and the terminator.
fn osc_reply(code: &str, body: &str, bell_terminated: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(code.len() + body.len() + 4);
    out.extend_from_slice(b"\x1b]");
    out.extend_from_slice(code.as_bytes());
    out.push(b';');
    out.extend_from_slice(body.as_bytes());
    out.extend_from_slice(osc_terminator(bell_terminated));
    out
}

/// A parameter as text, with the bytes that are not text replaced.
fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A palette index: the digits, and nothing else.
///
/// A parameter with a letter in it is **not** an index, and a parameter above
/// 255 is not one either — the palette has 256 entries and a program that
/// names a 256th one is naming something that does not exist.
fn parse_index(bytes: &[u8]) -> Option<u8> {
    if bytes.is_empty() || !bytes.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut value: u32 = 0;
    for b in bytes {
        value = value.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
        if value > 255 {
            return None;
        }
    }
    Some(value as u8)
}

impl Perform for Terminal {
    fn print(&mut self, c: char) {
        self.grid.print(c);
    }

    fn execute(&mut self, byte: u8) {
        if byte == 0x07 {
            self.bell_pending = true;
        }
        self.grid.execute(byte);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore || !intermediates.is_empty() {
            return;
        }
        match byte {
            b'7' => self.grid.save_cursor(),
            b'8' => self.grid.restore_cursor(),
            b'D' => self.grid.index(),
            b'E' => {
                self.grid.move_to(self.grid.cursor().row, 0);
                self.grid.index();
            }
            b'H' => self.grid.set_tab_stop(),
            b'M' => self.grid.reverse_index(),
            b'c' => {
                self.grid.reset();
                // A full reset ends the program that asked for synchronised
                // output, so the hold ends with it: the screen the person sees
                // must not be the frame from before the reset.
                self.sync_frame = None;
                self.sync_started = None;
            }
            b'=' | b'>' => {}
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        // `vte` 0.15 does **not** give a separate "private" flag: `?`, `<`, `=`
        // and `>` arrive as **intermediate bytes** (`advance_csi_entry`, branch
        // `0x3C..=0x3F` in `vte/src/lib.rs`). So `?` does not make a sequence
        // special — `CSI ? 25 l` is an ordinary `SM/RM` with a private number,
        // while `CSI > 0 c` (`DA2`) is a special form.
        //
        // This was a mistake that silently disabled two modes: with the wrong
        // reading of `CSI 4 h` (IRM) and `CSI 20 h` (LNM) they fell into the
        // private branch, where they do not exist, and neither worked — with no
        // error at all.
        let private_mode = intermediates.contains(&b'?');
        let special = intermediates.iter().any(|b| *b != b'?');
        let p = flat_params(params);

        // `DECRQM` — `CSI ? Ps $ p` — arrives with the `$` as an intermediate
        // byte, so it is **not** one of the `!special` sequences below and it
        // has to be caught before them. `$` is 0x24 and `?` is 0x3F: `vte`
        // collects both in the intermediate buffer (`advance_csi_entry`), which
        // is why `private_mode` above is a `contains` and not an equality.
        if action == 'p' && intermediates.contains(&b'$') {
            self.decrqm(private_mode, param_or(&p, 0, 0));
            return;
        }

        match action {
            '@' if !special => self.grid.insert_chars(param_or(&p, 0, 1) as usize),
            'A' if !special => self.grid.move_relative(-(param_or(&p, 0, 1) as i32), 0),
            'B' | 'e' if !special => self.grid.move_relative(param_or(&p, 0, 1) as i32, 0),
            'C' | 'a' if !special => self.grid.move_relative(0, param_or(&p, 0, 1) as i32),
            'D' if !special => self.grid.move_relative(0, -(param_or(&p, 0, 1) as i32)),
            'E' if !special => self.grid.move_line(param_or(&p, 0, 1) as i32, true),
            'F' if !special => self.grid.move_line(-(param_or(&p, 0, 1) as i32), true),
            'G' | '`' if !special => self
                .grid
                .move_to(self.grid.cursor().row, param_or(&p, 0, 1) - 1),
            'H' | 'f' if !special => {
                self.grid
                    .move_to(param_or(&p, 0, 1) - 1, param_or(&p, 1, 1) - 1);
            }
            'I' if !special => self.grid.tab(param_or(&p, 0, 1) as usize),
            'J' if !special => self.grid.erase_in_display(param_or(&p, 0, 0), private_mode),
            'K' if !special => self.grid.erase_in_line(param_or(&p, 0, 0), private_mode),
            'L' if !special => self.grid.insert_lines(param_or(&p, 0, 1) as usize),
            'M' if !special => self.grid.delete_lines(param_or(&p, 0, 1) as usize),
            'P' if !special => self.grid.delete_chars(param_or(&p, 0, 1) as usize),
            'S' if !special => self.grid.scroll_up(param_or(&p, 0, 1) as usize),
            'T' if !special => self.grid.scroll_down(param_or(&p, 0, 1) as usize),
            'X' if !special => self.grid.erase_chars(param_or(&p, 0, 1) as usize),
            'Z' if !special => self.grid.back_tab(param_or(&p, 0, 1) as usize),
            'b' if !special => self.grid.repeat_last(param_or(&p, 0, 1) as usize),
            // The **Device Attributes** queries. The arm has **no** `!special`
            // guard, because the secondary and the tertiary DA carry `>` and
            // `=` as intermediate bytes — `CSI > 0 c` is `special` by that
            // rule, and the arm decides which query it is from the
            // intermediates themselves.
            'c' => self.device_attributes(intermediates),
            'd' if !special => {
                self.grid
                    .move_to(param_or(&p, 0, 1) - 1, self.grid.cursor().col);
            }
            'g' if !special => self.grid.clear_tab_stop(param_or(&p, 0, 0) == 3),
            'h' if !special => {
                for n in p.iter().copied() {
                    self.set_mode(private_mode, n, true);
                }
                if p.is_empty() {
                    self.set_mode(private_mode, 0, true);
                }
            }
            'l' if !special => {
                for n in p.iter().copied() {
                    self.set_mode(private_mode, n, false);
                }
            }
            'm' if !special => self.sgr(&params_with_subparams(params)),
            'n' if !special => {
                let n = param_or(&p, 0, 0);
                if n == 5 {
                    self.replies.push(b"\x1b[0n".to_vec());
                } else if n == 6 {
                    let c = self.grid.cursor();
                    self.replies
                        .push(format!("\x1b[{};{}R", c.row + 1, c.col + 1).into_bytes());
                }
            }
            // `DECSCA` — `CSI Ps " q` (`"` is an intermediate byte, so it is
            // `special`, not the `!special` arm below). `Ps = 1` protects the
            // cells written next; `0` (or no parameter) and `2` unprotect
            // them (`xterm ctlseqs`, DECSCA).
            'q' if intermediates == b"\"" => match param_or(&p, 0, 0) {
                1 => self.set_attrs(|a| a.set_protected(true)),
                0 | 2 => self.set_attrs(|a| a.set_protected(false)),
                _ => {}
            },
            'r' if !special => {
                if private_mode {
                    self.grid.set_scroll_region(
                        Some(param_or(&p, 0, 1)),
                        Some(param_or(&p, 1, self.grid.rows())),
                    );
                } else {
                    self.grid
                        .set_scroll_region(p.first().copied(), p.get(1).copied());
                }
            }
            's' if !special => self.grid.save_cursor(),
            't' if !special => self.window_query(param_or(&p, 0, 0)),
            'u' if !special => self.grid.restore_cursor(),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell_terminated: bool) {
        let Some(first) = params.first() else {
            return;
        };
        // `OSC Ps ; Pt ; …`, **already split by `vte`**: `params[0]` is the number and
        // `params[1..]` are the content parts.
        //
        // This is not a style preference. `OSC 0 ; a title` arrives as `["0", "a
        // title"]`, and an earlier version of this function looked for a `;` **inside**
        // `params[0]` — where there is never one — so `code` and `payload` both came
        // back empty and **the window title was never set at all**. The `OSC 1337` image
        // work found it, because an image that never arrives and a title that never
        // arrives are the same bug.
        let code: &[u8] = first;
        let payload: &[&[u8]] = &params[1..];
        let number: u16 = code
            .iter()
            .filter(|b| b.is_ascii_digit())
            .fold(0u16, |a, b| {
                a.saturating_mul(10).saturating_add((b - b'0') as u16)
            });
        // The bound is on the **bytes**, over every part — and it is on bytes because an
        // attacker can send 4 KiB of four-byte characters and cross it that way, while the
        // character count looks harmless.
        //
        // **`OSC 52` and `OSC 1337` are exempt**, and they are the only two. The 4 KiB
        // bound is for a sequence this terminal does **not** understand. A clipboard write
        // of five kilobytes is ordinary, and a real PNG is always over four, so the
        // generic bound would drop both before the arms that apply the real caps were ever
        // reached. The caps that replace it are applied where the sequence is read — see
        // `osc_clipboard` (the **encoded** length, before any decoding) and `read_iterm2`.
        //
        // The bound that does apply to every `OSC`, these two included, is the one in
        // [`Terminal::bound_osc`]: a sequence that never ends cannot grow without a limit.
        let payload_bytes: usize = payload.iter().map(|p| p.len()).sum();
        if number != 52 && number != 1337 && payload_bytes > self.limits.sequence_bytes {
            return;
        }
        // `OSC 1337` is iTerm2's inline image. The payload arrives after the `1337;`, so the
        // caller has already split the number off and `payload` is everything the sender put
        // between `1337;` and the terminator. `OSC 1337` is iTerm2's inline image.
        //
        // The parser takes the params and works out which is which.
        if number == 1337 {
            let rest = &params[1..];
            self.take_image(
                self.image_protocols
                    .read_iterm2(rest, self.limits.inline_image_bytes),
            );
            return;
        }
        if (0..=2).contains(&number) {
            // Every part after the number, joined by a `;` — because a title may contain
            // one, and vte has already split on it.
            let title = payload
                .iter()
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect::<Vec<_>>()
                .join(";");
            let title = title.trim_end_matches('\u{7}');
            // The bound is measured in **bytes**, not in characters: an attacker
            // can send 4 KiB of four-byte characters and cross the bound in
            // bytes that way, while the character count looks harmless.
            self.grid.title = if title.len() > self.limits.sequence_bytes {
                String::new()
            } else {
                title.to_string()
            };
            return;
        }
        // The palette: `OSC 4`, `OSC 10`, `OSC 11`, `OSC 12` and their resets
        // (`104`, `110`–`112`).
        //
        // The **bound above** has already been applied: a sequence whose
        // payload is over `terminal.max_sequence_len` never reaches this
        // point, which is what keeps a flood of palette changes from becoming
        // a flood of work.
        match number {
            4 => self.osc_palette(params, bell_terminated),
            10 => self.osc_default_colour(DefaultColour::Fg, "10", params, bell_terminated),
            11 => self.osc_default_colour(DefaultColour::Bg, "11", params, bell_terminated),
            12 => self.osc_default_colour(DefaultColour::Cursor, "12", params, bell_terminated),
            104 => self.osc_reset_palette(params),
            110 => self.reset_default_colour(DefaultColour::Fg),
            111 => self.reset_default_colour(DefaultColour::Bg),
            112 => self.reset_default_colour(DefaultColour::Cursor),
            // The two sequences a program uses to say where it is and what its
            // text points at. Both are **untrusted input** and both are
            // bounded: the sequence bound above has already been applied to
            // the payload, the link table is capped, and the working directory
            // is parsed and refused when it is not a path.
            7 => self.osc_cwd(params),
            8 => self.osc_hyperlink(params),
            // The clipboard from the other end. The **cap is applied here**,
            // before any base64 decoding — see `osc_clipboard` for why the
            // number lives in the engine.
            52 => self.osc_clipboard(params),
            // The shell's own marks — where the prompt starts, where the
            // command's text starts, where the output starts and how the
            // command ended.
            133 => self.osc_shell_mark(payload),
            _ => {}
        }
    }

    fn hook(&mut self, _params: &Params, _intermediates: &[u8], _ignore: bool, action: char) {
        self.dcs_action = action as u8;
        self.dcs.clear();
    }

    fn put(&mut self, byte: u8) {
        // The image limit is a second, tighter bound applied where the image is parsed.
        if self.dcs.len() < self.limits.sequence_bytes {
            self.dcs.push(byte);
        }
    }

    fn unhook(&mut self) {
        // APC (`_`) is kitty's graphics protocol. DCS (`P`) is sixel, which is **v2**,
        // so it is collected and dropped — deliberately, and not by accident: `hook` now
        // records which one this was.
        if self.dcs_action == b'_' {
            self.take_image(
                self.image_protocols
                    .read_kitty(&self.dcs, self.limits.inline_image_bytes),
            );
        }
        self.dcs.clear();
        self.dcs_action = 0;
    }
}
