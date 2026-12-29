//! The scrollback: compact **runs**, the spill file, and the 1 M-line budget.
//!
//! ## What the scrollback is
//!
//! A row that scrolls off the top of the screen is gone for ever if nobody
//! saves it.
//!
//! ## Why the old layout cannot hold a million lines
//!
//! The scrollback was a `VecDeque<Line>`, and one `Line` is a `Vec<Cell>` of
//! **20 bytes per cell**. A million lines of 120 columns is therefore
//! `1 000 000 × 120 × 20 B` = **2.9 GB** — and that is with the *empty* cells
//! of every line counted, which is most of them. The budget row allows
//! **150 MiB**. The two numbers are 19× apart, so no amount of tuning saves the
//! old layout: the history has to be **stored differently**, not held longer.
//!
//! ## What this module stores
//!
//! Three kinds of line, from the newest to the oldest:
//!
//! * the **hot** lines — the newest `terminal.scrollback_hot_lines` (2 000) —
//!   stay as plain `Line`s, because they are the ones a person scrolls to;
//! * the older lines are gathered into **blocks** of
//!   `terminal.scrollback_block_lines` (256) lines, and a block is stored as
//!   **one compressed buffer**;
//! * the blocks beyond `terminal.scrollback_spill_lines` (200 000) are
//!   **written to a file** and read back when the person scrolls there.
//!
//! ## The "run" is a **diff against the block's default**
//!
//! A terminal line is mostly spaces with the default colours, so a block stores
//! one **default style** (the most frequent `(fg, bg, attrs)` in the block) and
//! every cell that differs from it names a style in a small table. A cell that
//! is a blank with the default style costs **one byte**. The bytes are then
//! compressed: the choice of codec is a **measurement**, not a preference.
//!
//! ## Why the round trip has to be exact
//!
//! The history is what a person scrolls back to read, copies out of and
//! searches in. A line that comes back with a lost combining mark, a lost
//! wide-cell marker or a lost "this row continues in the next one" flag is a
//! **different text** — and the difference is invisible until the day it is
//! copied into a bug report. So the encoding keeps all of it, and
//! `tests/scrollback.rs` pushes 10 000 random lines through it and compares
//! them one by one.
//!
//! ## The spill file
//!
//! One file per session, `0600`, in `terminal.scrollback_spill_dir` (empty =
//! the state directory), named after the **process id** and a process-wide
//! serial so that an orphan is recognisable and two sessions in one process
//! never share a path. It is removed when the session closes, and a file whose
//! owner is **no longer running** is removed by the next session that starts
//! — which is decided by an **advisory lock**, not by the process id alone:
//! the id in the name is for a human, the lock is the fact.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::attrs::CellAttrs;
use crate::cell::{Cell, CellWidth};
use crate::color::Color;
use crate::grid::Line;

/// The default number of newest lines kept as plain `Line`s.
///
/// It is the schema's `terminal.scrollback_hot_lines` default, and it lives
/// here for the same reason [`crate::DEFAULT_SCROLLBACK_LINES`] does: this
/// crate is a **lower** layer and must not depend on `emuterra-session`, so
/// the default is here, the source is one, and `session` reads it through this
/// constant rather than restating it.
///
/// **2 000 lines**. A plain `Line` is one 20-byte `Cell` per column: 1 685
/// bytes at 80 columns, measured by `examples/scrollback_hot_measure.rs`,
/// against 18.7 bytes for a line in a compressed block. 20 000 hot lines were
/// 31.5 MiB of a 50 000-line history at 80 columns (23 MB at the window's own
/// width) and put a session at 25.8 MiB against the 8 MiB
/// `gui_rss_per_session` bound. 2 000 lines are about 80 screens of 24 rows:
/// far more than a person scrolls through without ever hitting a block, a
/// block costs one decode (about a millisecond) when the person does go
/// further, and a filled pane's history is 3.4 MiB at 80 columns.
pub const DEFAULT_HOT_LINES: usize = 2_000;

/// The default number of lines one compressed block holds.
///
/// The schema's `terminal.scrollback_block_lines` default, for the reason
/// [`DEFAULT_HOT_LINES`] gives.
pub const DEFAULT_BLOCK_LINES: usize = 256;

/// The default number of lines kept **in memory** before the older ones go to
/// the spill file.
///
/// The schema's `terminal.scrollback_spill_lines` default, for the reason
/// [`DEFAULT_HOT_LINES`] gives.
pub const DEFAULT_MEMORY_LINES: usize = 200_000;

/// The prefix of the spill file's name.
const SPILL_PREFIX: &str = "emuterra-scrollback-";

/// The suffix of the spill file's name.
const SPILL_SUFFIX: &str = ".bin";

/// The process-wide serial that makes each [`Scrollback`]'s spill file name
/// unique (CODE-B-11). The process id alone was shared by every session in one
/// window, so the second session's first spill removed or collided with the
/// first session's file.
static NEXT_SPILL_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The deflate level the blocks are compressed with.
///
/// Level 6 is zlib's default, and it is the point where the ratio stops
/// paying for the time: on the same corpus, level 1 gave 43 748 bytes where
/// levels 6 and 9 both gave 7 781, and level 9 was no smaller than level 6.
const COMPRESSION_LEVEL: u8 = 6;

/// How a block's bytes are compressed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Codec {
    /// The bytes as they are — no compression at all.
    #[default]
    None,
    /// Raw deflate, through `miniz_oxide`.
    Deflate,
}

impl Codec {
    /// Compresses `data`.
    pub fn compress(self, data: &[u8]) -> Vec<u8> {
        match self {
            Codec::None => data.to_vec(),
            Codec::Deflate => {
                let mut out = miniz_oxide::deflate::compress_to_vec(data, COMPRESSION_LEVEL);
                // **The shrink is not a detail.** `miniz_oxide`'s
                // `compress_to_vec` allocates a buffer of `input.len() / 2` and
                // never gives the rest back, so a 57 KB block that compresses
                // to 3.3 KB **holds** 28 KB of memory. Measured on a million
                // lines of the fixture corpus: 133.7 MiB of RSS without the
                // shrink and **70.8 MiB** with it. The row
                // `gui_scrollback_1m_lines` allows 150 MiB, so the difference
                // is the difference between passing and not.
                out.shrink_to_fit();
                out
            }
        }
    }

    /// Decompresses `data`.
    ///
    /// `Err` when the bytes are not what this codec wrote — which is what a
    /// truncated file or a foreign one produces.
    pub fn decompress(self, data: &[u8]) -> Result<Vec<u8>, DecodeError> {
        match self {
            Codec::None => Ok(data.to_vec()),
            Codec::Deflate => miniz_oxide::inflate::decompress_to_vec(data)
                .map_err(|e| DecodeError::Compression(e.to_string())),
        }
    }
}

/// Why a block could not be read back.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DecodeError {
    /// The bytes are not a block this build wrote.
    Format(String),
    /// The bytes are compressed and could not be decompressed.
    Compression(String),
    /// The bytes ended in the middle of a block.
    Truncated,
}

impl From<std::str::Utf8Error> for DecodeError {
    fn from(e: std::str::Utf8Error) -> Self {
        DecodeError::Format(format!("the bytes are not text: {e}"))
    }
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Format(why) => write!(f, "the block is not one this build wrote: {why}"),
            DecodeError::Compression(why) => {
                write!(f, "the block could not be decompressed: {why}")
            }
            DecodeError::Truncated => write!(f, "the block ends in the middle of a line"),
        }
    }
}

/// How a scrollback is shaped.
///
/// The four numbers are the four a person configures — and they arrive
/// together from the schema, so they are one struct rather than four
/// arguments that can be mixed up.
#[derive(Clone, Debug)]
pub struct ScrollbackConfig {
    /// How many lines the scrollback keeps (`0` = unbounded).
    pub limit: usize,
    /// How many of the newest lines stay as plain `Line`s.
    pub hot_lines: usize,
    /// How many lines one compressed block holds.
    pub block_lines: usize,
    /// How many lines stay **in memory**; the older ones are written to the
    /// spill file. `0` = everything stays in memory.
    pub memory_lines: usize,
    /// Where the spill file lives. `None` = nothing is ever spilled.
    pub spill_dir: Option<PathBuf>,
    /// How the blocks are compressed.
    pub codec: Codec,
}

impl Default for ScrollbackConfig {
    /// The shape a scrollback has when nothing says otherwise.
    ///
    /// Every number is the schema's own default, read through this crate's
    /// constants — never written out here a second time.
    fn default() -> Self {
        ScrollbackConfig {
            limit: crate::DEFAULT_SCROLLBACK_LINES,
            hot_lines: DEFAULT_HOT_LINES,
            block_lines: DEFAULT_BLOCK_LINES,
            memory_lines: DEFAULT_MEMORY_LINES,
            spill_dir: None,
            codec: Codec::Deflate,
        }
    }
}

impl ScrollbackConfig {
    /// A configuration with only the **limit** set.
    ///
    /// What [`crate::Grid::with_scrollback`] uses, so that the old
    /// constructor keeps meaning what it meant.
    pub fn with_limit(limit: usize) -> Self {
        ScrollbackConfig {
            limit,
            ..ScrollbackConfig::default()
        }
    }
}

/// Where a block's bytes are.
#[derive(Clone, Debug)]
enum Payload {
    /// In memory, compressed.
    Memory(Vec<u8>),
    /// In the spill file, at `offset`, `len` bytes long.
    Spilled { offset: u64, len: u64 },
}

/// One block of history.
#[derive(Clone, Debug)]
struct Block {
    /// How many lines the block holds.
    lines: u32,
    /// How many lines at the **front** of the block have been trimmed away.
    ///
    /// The block is not re-encoded when the limit cuts into it: the lines that
    /// are gone are counted here instead, and the reader skips them. A trim
    /// that re-encoded every block would write the whole history again for
    /// every line that falls off the front.
    skip: u32,
    /// The indices of the lines that carry `OSC 133` marks, ascending.
    ///
    /// The block is **trimmed** one line at a time and the line that goes is
    /// not read — reading it would mean decoding the block on every push
    /// once the history is at its limit. So the block says which of its lines
    /// carry marks, and the count of the marked lines in the history stays
    /// right without a single decode.
    marked_at: Vec<u16>,
    /// A number that says **which** block this is.
    ///
    /// The decoded-block cache is keyed by it, because a block's *index* in
    /// the queue changes when an older block is dropped, and an index would
    /// then point at a different block with the same number.
    serial: u64,
    /// The bytes.
    payload: Payload,
}

impl Block {
    /// How many lines of this block are still there.
    fn live(&self) -> usize {
        (self.lines - self.skip) as usize
    }
}

/// The blocks' **offsets** — how many lines each block holds, and where a
/// row is found.
///
/// ## Why this is a tree and not a list of offsets
///
/// A row's place in the history is the sum of the live lines of every block
/// before it, so a **list of offsets** would have to be rebuilt whenever a
/// block's size changes. The block that is trimmed is the **oldest** one, and
/// it loses a line on **every push** once the history is at its limit — so a
/// list of offsets would be rebuilt a million times, and each rebuild is a
/// walk over four thousand blocks.
///
/// A **Fenwick tree** over the blocks' live counts answers both questions in
/// `O(log blocks)`:
///
/// * *how many lines are before this block* — a prefix sum, and
/// * *which block holds this row* — a search by order, which is a binary
///   search over the same sums.
///
/// The tree is **appended to** when a block is closed and **one entry is
/// changed** when a block loses or gains a line, so nothing is ever rebuilt.
///
/// ## The slots
///
/// A block's slot is its place in the tree, and it never changes: a block that
/// is trimmed away from the front leaves its slot behind with a count of
/// zero, and the blocks after it keep their slots. [`Scrollback::slot_base`]
/// says which slot the **first** block holds, so the slot of the block at
/// position `i` is `slot_base + i`.
#[derive(Debug, Default)]
struct BlockIndex {
    /// The Fenwick tree itself, one entry per slot.
    ///
    /// The tree is 1-based: the slot `s` is the entry `s + 1`.
    tree: Vec<u64>,
}

impl BlockIndex {
    /// An empty index.
    fn new() -> Self {
        Self { tree: Vec::new() }
    }

    /// How many slots the index holds.
    fn len(&self) -> usize {
        self.tree.len()
    }

    /// Removes the newest slot. No other node covers it.
    fn pop(&mut self) {
        self.tree.pop();
    }

    /// Adds a slot with `value` lines in it.
    ///
    /// The slot is the next one — the blocks are closed in order, so the
    /// slots are handed out in order too.
    fn push(&mut self, value: u64) {
        let i = self.tree.len() + 1;
        // The node's own range is `(i - lowbit(i), i]`, and the value of the
        // node is the sum of that range. The range holds the new value and
        // the ranges of the node's children, so the sum is the value plus
        // the children — and the children are the nodes the standard
        // decomposition of the range names.
        let low = i.isolate_lowest_one();
        let mut sum = value;
        let mut j = i - 1;
        while j > i - low {
            sum += self.tree[j - 1];
            j -= j.isolate_lowest_one();
        }
        self.tree.push(sum);
    }

    /// Changes the count of the slot at `slot` by `delta`.
    fn add(&mut self, slot: usize, delta: i64) {
        let mut i = slot + 1;
        while i <= self.tree.len() {
            self.tree[i - 1] = (self.tree[i - 1] as i64 + delta) as u64;
            i += i.isolate_lowest_one();
        }
    }

    /// How many lines the first `count` slots hold.
    fn prefix(&self, count: usize) -> u64 {
        let mut i = count;
        let mut sum = 0u64;
        while i > 0 {
            sum += self.tree[i - 1];
            i -= i.isolate_lowest_one();
        }
        sum
    }

    /// The slot that holds the `k`-th line, counted from the oldest.
    ///
    /// `None` when the index holds fewer than `k + 1` lines.
    fn find_by_order(&self, k: u64) -> Option<usize> {
        if self.tree.is_empty() {
            return None;
        }
        // The binary lifting: the largest number of slots whose lines are all
        // within the first `k + 1` lines is the slot before the one that
        // holds the row.
        let mut idx = 0usize;
        let mut sum = 0u64;
        let mut bit = 1usize << (usize::BITS - 1 - self.tree.len().leading_zeros());
        while bit > 0 {
            let next = idx + bit;
            if next <= self.tree.len() && sum + self.tree[next - 1] <= k {
                idx = next;
                sum += self.tree[next - 1];
            }
            bit >>= 1;
        }
        if idx >= self.tree.len() {
            None
        } else {
            Some(idx)
        }
    }
}

/// The scrollback: the hot lines, the blocks, and the spill file.
pub struct Scrollback {
    /// The newest lines, as plain `Line`s.
    hot: VecDeque<Line>,
    /// The lines of the block that is being filled.
    builder: VecDeque<Line>,
    /// The older lines, as compressed blocks — oldest first.
    blocks: VecDeque<Block>,
    /// The blocks' **offsets**: how many lines each block holds.
    ///
    /// This is what makes a row's lookup a **binary search** and not a walk
    /// from the front of the block list: the tree holds each block's live
    /// count, so the block that holds a row is found by a search over the
    /// sums.
    index: BlockIndex,
    /// The slot of the **first** block in [`Scrollback::blocks`].
    ///
    /// The slots of the blocks that were trimmed away stay in the tree with a
    /// count of zero, so the blocks that are still there keep their slots and
    /// the tree is never rebuilt.
    slot_base: usize,
    /// How many blocks the lookups have **looked at**.
    ///
    /// The instrument for the claim that a row is found in the same time
    /// wherever it is in the history: a lookup that walks the block list from
    /// the front looks at every block before the one that holds the row.
    examinations: std::sync::atomic::AtomicU64,
    /// How many rows have been **copied out** of a block.
    ///
    /// The instrument for the claim that a copy of a million lines does not
    /// copy the rows twice: the walk hands the rows over **by reference**,
    /// and a row-at-a-time read copies every row out of the block it is in.
    clones: std::sync::atomic::AtomicU64,
    /// The file the oldest blocks are written to.
    spill: Option<SpillFile>,
    /// The shape.
    config: ScrollbackConfig,
    /// How many lines the scrollback holds.
    total: usize,
    /// How many of those lines live in the spill file.
    spilled: usize,
    /// The number the next block gets.
    next_serial: u64,
    /// Recently decoded blocks, so nearby reverse scans do not reload the same
    /// compressed or spilled block after crossing into another block.
    cache: Mutex<VecDeque<(u64, Vec<Line>)>>,
    /// The width the history's plain rows are laid at.
    ///
    /// The rows of a history laid at 100 columns and the rows of the same
    /// history laid at 200 columns are different rows, so the width is
    /// remembered **with** the rows: a request for the width the history is
    /// already at is answered from the history itself, and a request for
    /// another width re-lays it.
    laid_at: Option<u16>,
    /// The width the rows are **read** at — the width of the window.
    ///
    /// The blocks are re-laid when they are read, and this is the width they
    /// are re-laid to.
    read_at: u16,
    /// The re-lay of the history that is in progress.
    relay: Option<Relay>,
    /// The last thing that went wrong, if anything did.
    note: Mutex<Option<String>>,
    /// How many of the lines the history holds carry `OSC 133` marks.
    ///
    /// The grid needs the number to enforce its bound on the marks
    /// (`terminal.shell_marks_max`), and the grid cannot count them itself:
    /// a line that is trimmed out of the history takes its marks with it, and
    /// the grid never sees it go.
    marked: usize,
    /// How many lines have **left the history at the front** and are gone.
    ///
    /// ## Why a counter and not an index
    ///
    /// A position in the history is an **index from the oldest line**, and the
    /// index of a line **slides** when the oldest line is trimmed: the same
    /// index names a different line one push later. A selection or a search
    /// match stored as an index therefore slides under streaming output.
    ///
    /// This counter is the other half of the stable identity: a line's id is
    /// `dropped + its index from the oldest line`, and `dropped` **never goes
    /// back**. A trimmed line's id is below `dropped`, so it is gone and says
    /// so.
    ///
    /// It is a `u64` and it is **never decremented**: the ids of the lines
    /// that are still there must not change when other lines go, and a
    /// counter that could go back would make that impossible.
    ///
    /// It advances by one for every line that leaves the front — a **trim**
    /// (the limit cutting the oldest line), a **`pop_front`** (a **widening**
    /// resize pulling a line back onto the screen) and a **`clear`** (the
    /// whole history thrown away, which advances it by the number of lines
    /// that went).
    dropped: u64,
    /// The counter that says **"the rows are not the rows they were"**.
    ///
    /// A width change re-lays the rows: a logical line that was printed on
    /// three rows is printed on five at a narrower width, so the ids of the
    /// rows after it move. The epoch is bumped by every such change, and a
    /// selection or a set of matches taken under another epoch is **dropped**
    /// rather than applied to other text.
    ///
    /// It lives here because the **scrollback** is where the re-lays happen:
    /// the history is re-laid in pieces, one frame at a time, and every piece
    /// moves the ids of the rows that follow it. The grid bumps it for the
    /// events that are its own — a width change and the alternate screen.
    epoch: u32,
}

/// The re-lay of the history that is in progress.
///
/// ## Why it is resumable
///
/// A history of a million lines cannot be re-laid in one go: the work is
/// bounded by the frame (`terminal.reflow_budget_ms`), and a re-lay that
/// did not stop would be a window that stops drawing. So the state is here,
/// in the scrollback, and the next call carries on where the last one
/// stopped.
#[derive(Debug)]
struct Relay {
    /// The width the history is being re-laid to.
    width: u16,
    /// The block that is being re-laid.
    block: usize,
    /// The rows re-laid so far — the plain rows of the history.
    rows: Vec<Line>,
    /// Whether the builder's rows have been re-laid.
    builder_done: bool,
    /// How many source rows have been taken.
    taken: usize,
    /// How many rows the re-lay has produced.
    produced: usize,
    /// How many source rows there were when the re-lay started.
    total: usize,
}

/// How far the re-lay of the history has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReflowProgress {
    /// The width the history is being re-laid to.
    pub width: u16,
    /// Whether the whole history has been re-laid.
    pub done: bool,
    /// How many of the history's plain rows have been re-laid.
    pub rows_done: usize,
    /// How many plain rows the history held when the re-lay started.
    pub rows_total: usize,
    /// The width the history's rows are laid at now — the width they were
    /// laid at before the re-lay, while it is in progress.
    pub laid_at: Option<u16>,
}

impl Scrollback {
    /// An empty scrollback with the given shape.
    pub fn new(config: ScrollbackConfig) -> Self {
        Scrollback {
            hot: VecDeque::new(),
            builder: VecDeque::new(),
            blocks: VecDeque::new(),
            index: BlockIndex::new(),
            slot_base: 0,
            examinations: std::sync::atomic::AtomicU64::new(0),
            clones: std::sync::atomic::AtomicU64::new(0),
            spill: None,
            config,
            total: 0,
            spilled: 0,
            next_serial: 0,
            cache: Mutex::new(VecDeque::new()),
            laid_at: None,
            read_at: 0,
            relay: None,
            note: Mutex::new(None),
            marked: 0,
            dropped: 0,
            epoch: 0,
        }
    }

    /// The shape.
    pub fn config(&self) -> &ScrollbackConfig {
        &self.config
    }

    /// The width the history's rows are **read** at.
    ///
    /// The blocks are re-laid when they are read, and this is the width they
    /// are re-laid to. The window sets it when it is resized.
    pub fn set_read_width(&mut self, width: u16) {
        if self.read_at != width {
            self.read_at = width;
            // The cached block was laid at the old width; it is not the
            // answer to a question about the new one.
            self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    /// Says that the history starts out at `width`: an empty history is laid
    /// at every width, and the rows that will be pushed into it arrive at the
    /// width of the grid that owns it.
    ///
    /// Without it the read width stayed `0` until the first **width change**,
    /// so in a terminal that was never resized every pushed line reset the
    /// "laid at" cache and the next frame re-laid the **whole** history at the
    /// width it was already at — moving the epoch once per logical line and
    /// dropping every selection made before that frame.
    pub fn start_at_width(&mut self, width: u16) {
        self.set_read_width(width);
        if self.total == 0 && self.relay.is_none() {
            self.laid_at = Some(width);
        }
    }

    /// The width the history's plain rows are laid at.
    pub fn laid_at(&self) -> Option<u16> {
        self.laid_at
    }

    /// Re-lays the history's plain rows at `width`, in pieces that fit in
    /// `budget`.
    ///
    /// ## What it does, and what it does not
    ///
    /// The **screen** is re-laid at once when the window is resized — that
    /// is the part a person sees. The **history** is re-laid in pieces, here,
    /// because a history of a million lines cannot be re-laid in one frame.
    ///
    /// The re-lay is **resumable**: the state is in the scrollback, a call
    /// that runs out of budget leaves it where it was, and the next call
    /// carries on. And the **text is correct at every step**: the rows that
    /// have been re-laid are at the new width and the rows that have not are
    /// at the old one, and both hold the same text — only the wrapping
    /// differs, and the wrapping of a row the person has not reached yet is
    /// not what they are looking at.
    ///
    /// The **blocks** (the compressed part of the history) are re-laid when
    /// they are **read**, not here: they are the oldest rows, and a person
    /// who scrolls to them is asking for them.
    pub fn relay(&mut self, width: u16, budget: std::time::Duration) -> ReflowProgress {
        // The **cache**: a history that is already at this width is not
        // re-laid again. The width is the key — the rows of a history laid at
        // 100 columns and the rows of the same history laid at 200 columns
        // are different rows — and a window that is being dragged asks for
        // the same width on every frame.
        if self.laid_at == Some(width) && self.relay.is_none() {
            return self.relay_progress();
        }
        let start = std::time::Instant::now();
        // A re-lay for another width starts again: the rows it would
        // produce are the rows of *that* width.
        if self.relay.as_ref().map(|r| r.width) != Some(width) {
            // The rows the unfinished re-lay has taken are only in it.
            self.abort_relay();
            let total = self.builder.len() + self.hot.len();
            self.relay = Some(Relay {
                width,
                block: 0,
                rows: Vec::new(),
                builder_done: false,
                taken: 0,
                produced: 0,
                total,
            });
        }
        while start.elapsed() < budget {
            if !self.relay_step() {
                break;
            }
        }
        self.relay_progress()
    }

    /// One piece of the re-lay. `false` when there is nothing left to do.
    fn relay_step(&mut self) -> bool {
        let (width, builder_done, block) = match self.relay.as_ref() {
            Some(relay) => (relay.width, relay.builder_done, relay.block),
            None => return false,
        };
        // The **blocks** first: they are the oldest part of the history, and
        // they are the part that is compressed — so a block is decoded,
        // re-laid and encoded again.
        if block < self.blocks.len() {
            self.relay_block(block, width);
            if let Some(relay) = self.relay.as_mut() {
                relay.block += 1;
            }
            return true;
        }
        if !builder_done {
            // The builder's rows: one block's worth, and the oldest of the
            // plain rows.
            let rows: Vec<Line> = self.builder.drain(..).collect();
            let relaid = relay_rows(&rows, width);
            let produced = relaid.len();
            self.builder = relaid.into_iter().collect();
            // The rows were re-laid: they may now be a different number of
            // rows, so the ids of the rows that follow them move.
            self.bump_epoch();
            if let Some(relay) = self.relay.as_mut() {
                relay.builder_done = true;
                relay.taken += rows.len();
                relay.produced += produced;
            }
            return true;
        }
        if self.hot.is_empty() {
            self.relay_finish();
            return false;
        }
        // One group of the hot rows: the rows of one logical line.
        let group = take_group(&mut self.hot);
        let taken = group.len();
        let relaid = crate::grid::relay_group(&group, width as usize, 0);
        let produced = relaid.len();
        // The rows were re-laid: they may now be a different number of rows,
        // so the ids of the rows that follow them move.
        self.bump_epoch();
        if let Some(relay) = self.relay.as_mut() {
            relay.rows.extend(relaid);
            relay.taken += taken;
            relay.produced += produced;
        }
        true
    }

    /// Drops the cached rows of a block whose bytes are about to change.
    fn forget_decoded(&mut self, index: usize) {
        if let Some(serial) = self.blocks.get(index).map(|b| b.serial) {
            self.cache
                .get_mut()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(cached, _)| *cached != serial);
        }
    }

    /// Re-lays one block at `width` and puts it back.
    ///
    /// A block that has been **spilled** to the file keeps the width it was
    /// written at: the file is append-only and its offsets are the ones the
    /// session knows, and a history that is a million lines old is not the
    /// part a person is reading.
    fn relay_block(&mut self, index: usize, width: u16) {
        let Some(block) = self.blocks.get(index) else {
            return;
        };
        if matches!(block.payload, Payload::Spilled { .. }) {
            return;
        }
        let skip = block.skip as usize;
        let Some(lines) = self.decode_block(index) else {
            return;
        };
        // The rows that were dropped from the front of the block are gone;
        // the ones that are left are the history.
        let live: Vec<Line> = lines.into_iter().skip(skip).collect();
        let old_live = live.len();
        let relaid = relay_rows(&live, width);
        let bytes = encode_block(&relaid, self.config.codec);
        let new_live = relaid.len();
        self.forget_decoded(index);
        if let Some(block) = self.blocks.get_mut(index) {
            block.payload = Payload::Memory(bytes);
            block.lines = new_live as u32;
            block.skip = 0;
        }
        // The block holds a different number of rows now, and the tree says
        // so: the offsets of every block after it move.
        self.index
            .add(self.slot_base + index, new_live as i64 - old_live as i64);
        // The block now holds a different number of rows, and the history's
        // length is the sum of them.
        self.total = self.total + relaid.len() - old_live;
        // The block was re-laid: the ids of the rows that follow it move.
        self.bump_epoch();
    }

    /// The re-lay is over: the re-laid rows take the place of the plain rows.
    fn relay_finish(&mut self) {
        let Some(relay) = self.relay.take() else {
            return;
        };
        let mut hot: VecDeque<Line> = relay.rows.into_iter().collect();
        // The rows that arrived **during** the re-lay are at the old width:
        // they are the newest rows, and they are the ones a person is most
        // likely to be looking at.
        hot.extend(self.hot.drain(..));
        self.hot = hot;
        // The history now holds a different number of rows: a line that was
        // wrapped three ways at 80 columns is wrapped six ways at 40, and the
        // history's length is the sum of its rows.
        self.total = self.total + relay.produced - relay.taken;
        self.laid_at = Some(relay.width);
        // The re-lay is over: the ids of the rows after the re-laid ones are
        // the new ones.
        self.bump_epoch();
    }

    /// How far the re-lay has got.
    pub fn relay_progress(&self) -> ReflowProgress {
        match self.relay.as_ref() {
            Some(relay) => ReflowProgress {
                width: relay.width,
                done: false,
                rows_done: relay.taken,
                rows_total: relay.total,
                laid_at: self.laid_at,
            },
            None => ReflowProgress {
                width: self.laid_at.unwrap_or(self.read_at),
                done: true,
                rows_done: 0,
                rows_total: 0,
                laid_at: self.laid_at,
            },
        }
    }

    /// How many lines the scrollback holds.
    pub fn len(&self) -> usize {
        self.total
    }

    /// How many lines have **left the history at the front** and are gone.
    ///
    /// This is the counter the stable line ids are built on: the id of the
    /// line at index `i` (counted from the oldest line still here) is
    /// `dropped() + i`, and a line whose id is below `dropped()` is gone.
    ///
    /// It **never goes back** — not on a trim, not on a clear.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The epoch: the counter that says the rows are not the rows they were.
    ///
    /// See [`Scrollback`]'s own field of that name for why it exists. The
    /// grid's [`crate::Grid::reflow_epoch`] is this number.
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Moves the epoch on.
    ///
    /// The grid calls this for the events that are its own: a **width
    /// change** (the rows are re-laid) and the **alternate screen** (the
    /// rows of the other screen take the same ids).
    pub fn bump_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Whether the scrollback holds nothing.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// How many lines live in the spill file.
    pub fn spilled_lines(&self) -> usize {
        self.spilled
    }

    /// The spill file, if there is one.
    pub fn spill_path(&self) -> Option<&Path> {
        self.spill.as_ref().map(|f| f.path.as_path())
    }

    /// The last thing that went wrong, if anything did.
    ///
    /// A **sentence**, not a code: the caller puts it where a person reads it
    /// (the status strip), and a code would have to be translated there.
    pub fn note(&self) -> Option<String> {
        self.note.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Forgets the last fault, so that a new one is not hidden by an old one.
    pub fn clear_note(&mut self) {
        *self.note.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// How many bytes the scrollback holds **in memory**.
    ///
    /// The exact accounting, not an estimate: the hot lines' cells and
    /// clusters, the block that is being filled, and the bytes of the blocks
    /// that are still in memory. The lines in the spill file are **not**
    /// counted — they are on the disk, and the budget row is about the memory.
    pub fn memory_bytes(&self) -> usize {
        let mut total = 0usize;
        for line in self.hot.iter().chain(self.builder.iter()) {
            total += line_bytes(line);
        }
        for block in &self.blocks {
            if let Payload::Memory(bytes) = &block.payload {
                total += bytes.capacity();
            }
        }
        total
    }

    /// Puts a line at the end of the scrollback.
    pub fn push(&mut self, line: Line) {
        // A line that arrives now is at the width the window is at, so a
        // history that was laid at another width is no longer laid at one
        // width — and the cache must not claim that it is.
        if self.laid_at.is_some() && self.laid_at != Some(self.read_at) {
            self.laid_at = None;
        }
        self.hot.push_back(line);
        self.total += 1;
        if !self
            .hot
            .back()
            .map(|l| l.marks().is_empty())
            .unwrap_or(true)
        {
            self.marked += 1;
        }

        // The hot area has a size. A line that leaves it starts the next block.
        // A re-lay holds the oldest of the plain rows: none may move past them
        // into the next block until it has put them back.
        while self.relay.as_ref().is_none_or(|r| r.rows.is_empty())
            && self.hot.len() > self.config.hot_lines
        {
            let Some(line) = self.hot.pop_front() else {
                break;
            };
            self.builder.push_back(line);
            if self.builder.len() >= self.config.block_lines.max(1) {
                self.close_block();
            }
        }

        self.trim();
        self.spill_if_needed();
    }

    /// How many of the lines the history holds carry `OSC 133` marks.
    pub fn marked_lines(&self) -> usize {
        self.marked
    }

    /// Clears the `OSC 133` marks of the line at `index`.
    ///
    /// The grid calls it when it enforces its bound on the marks: the
    /// **oldest** marked line loses its marks, so that a stream of `OSC 133`
    /// costs a bounded amount.
    ///
    /// A line in a **compressed block** is cleared by decoding the block,
    /// clearing the line and encoding the block again. That is expensive and
    /// it happens rarely — the block is only touched when the line that is
    /// cleared is old enough to be in one.
    pub fn clear_marks(&mut self, index: usize) -> bool {
        if index >= self.total {
            return false;
        }
        // The blocks first, then the builder, then the hot rows.
        if let Some((position, within)) = self.locate_in_blocks(index) {
            return self.clear_marks_in_block(position, within);
        }
        let offset = self.lines_in_blocks();
        if index < offset + self.builder.len() {
            let line = &mut self.builder[index - offset];
            if line.marks().is_empty() {
                return false;
            }
            line.set_marks(crate::grid::LineMarks::default());
            self.marked = self.marked.saturating_sub(1);
            return true;
        }
        let hot_index = index - offset - self.builder.len();
        let Some(line) = self.hot.get_mut(hot_index) else {
            return false;
        };
        if line.marks().is_empty() {
            return false;
        }
        line.set_marks(crate::grid::LineMarks::default());
        self.marked = self.marked.saturating_sub(1);
        true
    }

    /// Clears the marks of one line of a block.
    fn clear_marks_in_block(&mut self, block: usize, within: usize) -> bool {
        let Some(mut lines) = self.decode_block(block) else {
            return false;
        };
        let Some(line) = lines.get_mut(within) else {
            return false;
        };
        if line.marks().is_empty() {
            return false;
        }
        line.set_marks(crate::grid::LineMarks::default());
        let encoded = encode_block(&lines, self.config.codec);
        self.forget_decoded(block);
        // The block's own list of the lines that carry marks.
        let marked_at: Vec<u16> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.marks().is_empty())
            .map(|(i, _)| i as u16)
            .collect();
        let spilled = matches!(
            self.blocks.get(block).map(|b| &b.payload),
            Some(Payload::Spilled { .. })
        );
        if spilled {
            // The block's bytes are in the file: the new ones are **written**
            // at the end of it and the block points at them. The file is
            // append-only, so the old bytes stay behind as garbage — the file
            // is the session's and it goes when the session does.
            let file = match self.spill_file() {
                Ok(file) => file,
                Err(_) => return false,
            };
            let (offset, len) = match file.write(&encoded) {
                Ok(written) => written,
                Err(_) => return false,
            };
            if let Some(block) = self.blocks.get_mut(block) {
                block.payload = Payload::Spilled { offset, len };
                block.marked_at = marked_at;
            }
        } else if let Some(block) = self.blocks.get_mut(block) {
            block.payload = Payload::Memory(encoded);
            block.marked_at = marked_at;
        }
        self.marked = self.marked.saturating_sub(1);
        true
    }

    /// The blocks' offsets, and how many blocks a lookup has looked at.
    fn block_live(&self, position: usize) -> usize {
        self.examinations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.blocks.get(position).map(|b| b.live()).unwrap_or(0)
    }

    /// The line at `index`, counting from the **oldest**.
    ///
    /// `Cow::Borrowed` for a line that is held as it is, `Cow::Owned` for one
    /// that had to be decoded out of a block.
    ///
    /// The block that holds the row is found by a **binary search** over the
    /// blocks' offsets, so a row is found in the same time wherever it is in
    /// the history — the walk from the front of the block list this replaces
    /// was `O(blocks)` per row, and a copy of a million lines was therefore
    /// **quadratic**.
    pub fn get(&self, index: usize) -> Option<Cow<'_, Line>> {
        if index >= self.total {
            return None;
        }
        let in_blocks = self.lines_in_blocks();
        if index < in_blocks {
            let (position, within) = self.locate_in_blocks(index)?;
            return Some(self.line_from_block(position, within));
        }
        let offset = in_blocks;
        if index < offset + self.builder.len() {
            return Some(Cow::Borrowed(&self.builder[index - offset]));
        }
        let hot_index = index - offset - self.builder.len();
        self.hot.get(hot_index).map(Cow::Borrowed)
    }

    /// How many lines the blocks hold.
    fn lines_in_blocks(&self) -> usize {
        let base = self.slot_base;
        (self.index.prefix(base + self.blocks.len()) - self.index.prefix(base)) as usize
    }

    /// The block that holds the row at `index`, and the row's place in it.
    ///
    /// `None` when the index is not in a block — the caller only asks for a
    /// row that is in one.
    ///
    /// The **slot** of the block is found by a search over the tree, and the
    /// row's place inside the block is the row's place among the block's live
    /// lines — the lines the trim took are counted in the block's own
    /// [`Block::skip`].
    fn locate_in_blocks(&self, index: usize) -> Option<(usize, usize)> {
        let slot = self.index.find_by_order(index as u64)?;
        if slot < self.slot_base {
            // The slot belongs to a block that was trimmed away — its count
            // is zero, so the search never lands on it.
            return None;
        }
        let position = slot - self.slot_base;
        let live = self.block_live(position);
        let block = self.blocks.get(position)?;
        let before = self.index.prefix(slot) - self.index.prefix(self.slot_base);
        let within = index - before as usize;
        if within >= live {
            // The row is not in this block after all — the tree and the
            // blocks disagree, and a row that is somewhere else is better
            // than a row that is wrong.
            return None;
        }
        Some((position, within + block.skip as usize))
    }

    /// How many blocks the lookups have **looked at**.
    ///
    /// The instrument for the claim that a row is found in the same time
    /// wherever it is in the history: a lookup that walks the block list from
    /// the front looks at every block before the one that holds the row, and
    /// this number says how many it looked at.
    ///
    /// It counts the blocks a lookup **examined** — one for a lookup that
    /// finds its block by the tree, and one for every block a lookup that
    /// walks the list would have passed.
    pub fn block_examinations(&self) -> u64 {
        self.examinations.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How many rows have been **copied out** of a block.
    ///
    /// The instrument for the claim that a copy of a million lines does not
    /// copy the rows twice: the walk hands the rows over **by reference**,
    /// and a row-at-a-time read copies every row out of the block it is in.
    pub fn cloned_rows(&self) -> u64 {
        self.clones.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The newest line.
    fn newest(&self) -> Option<Cow<'_, Line>> {
        let plain = self.hot.back().or_else(|| match self.relay.as_ref() {
            // A re-lay holds the rows it has done beside the queue.
            Some(relay) => relay.rows.last().or_else(|| self.builder.back()),
            None => self.builder.back(),
        });
        match plain {
            Some(line) => Some(Cow::Borrowed(line)),
            None => self.get(self.total.checked_sub(1)?),
        }
    }

    /// Whether the newest line continues in the screen's first row.
    pub(crate) fn newest_wraps(&self) -> bool {
        self.newest().is_some_and(|l| l.wrapped)
    }

    /// Whether a re-lay pushed the newest line out of the screen.
    pub(crate) fn newest_from_reflow(&self) -> bool {
        self.newest().is_some_and(|l| l.from_reflow)
    }

    /// Says that the newest line does not continue.
    pub(crate) fn end_newest_line(&mut self) {
        if self.newest_wraps() {
            if let Some(mut line) = self.pop_back() {
                line.wrapped = false;
                self.push(line);
            }
        }
    }

    /// Takes the **newest** line out of the scrollback.
    pub(crate) fn pop_back(&mut self) -> Option<Line> {
        self.abort_relay();
        if self.hot.is_empty() && self.builder.is_empty() {
            self.open_newest_block();
        }
        let line = self.hot.pop_back().or_else(|| self.builder.pop_back())?;
        if !line.marks().is_empty() {
            self.marked = self.marked.saturating_sub(1);
        }
        self.total -= 1;
        Some(line)
    }

    /// Turns the newest block back into plain rows.
    fn open_newest_block(&mut self) {
        let Some(last) = self.blocks.len().checked_sub(1) else {
            return;
        };
        let Some(lines) = self.decode_block(last) else {
            return;
        };
        let Some(block) = self.blocks.pop_back() else {
            return;
        };
        self.index.pop();
        if matches!(block.payload, Payload::Spilled { .. }) {
            self.spilled -= block.live();
        }
        self.builder
            .extend(lines.into_iter().skip(block.skip as usize));
    }

    /// Ends a re-lay that is under way, keeping what it has done.
    fn abort_relay(&mut self) {
        if self.relay.is_some() {
            self.relay_finish();
            self.laid_at = None;
        }
    }

    /// The **oldest** line, without taking it out.
    ///
    pub fn front(&self) -> Option<Line> {
        self.get(0).map(Cow::into_owned)
    }

    /// Takes the **oldest** line out of the scrollback.
    pub fn pop_front(&mut self) -> Option<Line> {
        if self.total == 0 {
            return None;
        }
        // The oldest line is in the first block that still has one.
        let mut taken = None;
        for (i, block) in self.blocks.iter().enumerate() {
            if block.live() > 0 {
                taken = Some((i, block.skip as usize));
                break;
            }
        }
        if let Some((i, within)) = taken {
            let line = self.line_from_block(i, within).into_owned();
            let mut dropped = false;
            if !line.marks().is_empty() {
                self.marked = self.marked.saturating_sub(1);
            }
            if let Some(block) = self.blocks.get_mut(i) {
                if block.marked_at.first() == Some(&(within as u16)) {
                    block.marked_at.remove(0);
                }
                block.skip += 1;
                if block.skip >= block.lines {
                    dropped = true;
                }
            }
            // The block holds one line less: the tree says so, or the offsets
            // would name the wrong block for every row after this one.
            self.index.add(self.slot_base + i, -1);
            self.total -= 1;
            // The line left the **front** of the history: its slot is spent,
            // and the counter that names the slots moves on.
            self.dropped += 1;
            if dropped {
                if let Some(block) = self.blocks.pop_front() {
                    let live = block.live();
                    self.total -= live;
                    if matches!(block.payload, Payload::Spilled { .. }) {
                        self.spilled -= live;
                    }
                }
                // The blocks that are left move one place nearer the front,
                // and their slots move with them.
                self.slot_base += 1;
            }
            return Some(line);
        }
        if let Some(line) = self.builder.pop_front() {
            if !line.marks().is_empty() {
                self.marked = self.marked.saturating_sub(1);
            }
            self.total -= 1;
            self.dropped += 1;
            return Some(line);
        }
        let line = self.hot.pop_front();
        if let Some(l) = &line {
            if !l.marks().is_empty() {
                self.marked = self.marked.saturating_sub(1);
            }
        }
        if line.is_some() {
            self.total -= 1;
            self.dropped += 1;
        }
        line
    }

    /// Throws the scrollback away and reports how many lines went.
    pub fn clear(&mut self) -> usize {
        let n = self.total;
        self.hot.clear();
        self.builder.clear();
        self.blocks.clear();
        // The blocks are gone, and so are their slots: the tree starts again.
        self.index = BlockIndex::new();
        self.slot_base = 0;
        self.total = 0;
        self.spilled = 0;
        self.marked = 0;
        // Every line that went took a slot with it, and the counter that
        // names the slots moves on by exactly that many — so the **screen's**
        // rows keep their ids across a clear (the history's rows went, the
        // screen's did not).
        self.dropped += n as u64;
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        n
    }

    /// Every line, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = Cow<'_, Line>> + '_ {
        (0..self.total).map(move |i| self.get(i).unwrap_or_else(|| Cow::Owned(Line::blank(0))))
    }

    /// The lines from `index` down to the oldest, **newest first**.
    ///
    /// ## Why this exists
    ///
    /// The search reads the history backwards, and [`Scrollback::get`] is the
    /// wrong shape for that: it walks the block list from the front for every
    /// single line, so reading a million lines that way is a million walks over
    /// four thousand blocks.
    ///
    /// This iterator walks the blocks **once each, in the order it visits
    /// them**, and every block is decoded **once** per pass — the decoded block
    /// is the scrollback's own cache, and the iterator visits the blocks in the
    /// same order the cache holds them.
    ///
    /// ## The order
    ///
    /// The three kinds of line are held in three places — the compressed
    /// blocks (oldest), the block being filled, and the hot lines (newest) —
    /// and this iterator walks them **newest first**: the hot lines from their
    /// end, then the block being filled from its end, then the blocks from the
    /// newest to the oldest.
    pub fn iter_rev_from(&self, index: usize) -> RevFrom<'_> {
        RevFrom::new(self, index)
    }

    /// Encodes the lines that are being gathered into the next block.
    fn close_block(&mut self) {
        if self.builder.is_empty() {
            return;
        }
        let lines: Vec<Line> = self.builder.drain(..).collect();
        let bytes = encode_block(&lines, self.config.codec);
        let serial = self.next_serial;
        self.next_serial += 1;
        // Which of the block's lines carry `OSC 133` marks — so that the
        // trim can keep the count of the marked lines right without reading
        // the line it drops.
        let marked_at: Vec<u16> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.marks().is_empty())
            .map(|(i, _)| i as u16)
            .collect();
        self.blocks.push_back(Block {
            lines: lines.len() as u32,
            skip: 0,
            marked_at,
            serial,
            payload: Payload::Memory(bytes),
        });
        // The new block's **slot**: the blocks are closed in order, so the
        // slot is the next one the tree has not used.
        debug_assert_eq!(self.index.len(), self.slot_base + self.blocks.len() - 1);
        self.index.push(lines.len() as u64);
    }

    /// Cuts the oldest lines off until the limit is met.
    ///
    /// The cut is at a **block boundary** wherever it can be: a block that is
    /// entirely older than the limit is dropped whole, and a block that the
    /// limit cuts into loses its oldest lines one at a time.
    fn trim(&mut self) {
        let limit = self.config.limit;
        if limit == 0 {
            return;
        }
        while self.total > limit {
            // The oldest block first.
            let mut from_block = false;
            if let Some(block) = self.blocks.front_mut() {
                if block.skip < block.lines {
                    // The line that goes is **not** read — reading it would
                    // mean decoding the block on every push. The block says
                    // which of its lines carry marks, so the count of the
                    // marked lines stays right.
                    if block.marked_at.first() == Some(&(block.skip as u16)) {
                        block.marked_at.remove(0);
                        self.marked = self.marked.saturating_sub(1);
                    }
                    block.skip += 1;
                    self.total -= 1;
                    from_block = true;
                    // The block holds one line less: the tree says so, or the
                    // offsets would name the wrong block for every row after
                    // this one.
                    self.index.add(self.slot_base, -1);
                    // The line is **gone**: its slot is spent, and the
                    // counter that names the slots moves on. Without it, a line's id
                    // slides when the history is trimmed.
                    self.dropped += 1;
                    if matches!(block.payload, Payload::Spilled { .. }) {
                        self.spilled -= 1;
                    }
                    if block.skip >= block.lines {
                        // The block is empty now: it goes, and the lines it
                        // held were already counted off one at a time.
                        if let Some(block) = self.blocks.pop_front() {
                            let live = block.live();
                            self.total -= live;
                            if matches!(block.payload, Payload::Spilled { .. }) {
                                self.spilled -= live;
                            }
                        }
                        // The blocks that are left move one place nearer the
                        // front, and their slots move with them.
                        self.slot_base += 1;
                    }
                }
            }
            if from_block {
                continue;
            }
            if !self.builder.is_empty() {
                let line = self.builder.pop_front();
                if !line.map(|l| l.marks().is_empty()).unwrap_or(true) {
                    self.marked = self.marked.saturating_sub(1);
                }
                self.total -= 1;
                self.dropped += 1;
                continue;
            }
            if !self.hot.is_empty() {
                let line = self.hot.pop_front();
                if !line.map(|l| l.marks().is_empty()).unwrap_or(true) {
                    self.marked = self.marked.saturating_sub(1);
                }
                self.total -= 1;
                self.dropped += 1;
                continue;
            }
            break;
        }
    }

    /// Writes the oldest blocks to the spill file until the memory is under
    /// the limit.
    fn spill_if_needed(&mut self) {
        let memory_limit = self.config.memory_lines;
        if memory_limit == 0 {
            return;
        }
        while self.total - self.spilled > memory_limit {
            // The first block that is still in memory.
            let Some(index) = self
                .blocks
                .iter()
                .position(|b| matches!(b.payload, Payload::Memory(_)))
            else {
                break;
            };
            if let Err(why) = self.spill_block(index) {
                self.set_note(format!(
                    "the scrollback could not be written to disk: {why}"
                ));
                break;
            }
        }
    }

    /// Writes one block to the spill file and forgets its bytes.
    fn spill_block(&mut self, index: usize) -> Result<(), SpillError> {
        let bytes = match &mut self.blocks[index].payload {
            Payload::Memory(bytes) => std::mem::take(bytes),
            Payload::Spilled { .. } => return Ok(()),
        };
        let file = match self.spill_file() {
            Ok(file) => file,
            Err(why) => {
                // Put the bytes back: a failure to spill must not lose the
                // history.
                if let Some(block) = self.blocks.get_mut(index) {
                    block.payload = Payload::Memory(bytes);
                }
                return Err(why);
            }
        };
        let written = file.write(&bytes);
        match written {
            Ok((offset, len)) => {
                let live = self.blocks[index].live();
                self.blocks[index].payload = Payload::Spilled { offset, len };
                self.spilled += live;
                Ok(())
            }
            Err(e) => {
                if let Some(block) = self.blocks.get_mut(index) {
                    block.payload = Payload::Memory(bytes);
                }
                Err(SpillError::Io(e))
            }
        }
    }

    /// The spill file, created the first time it is needed.
    fn spill_file(&mut self) -> Result<&mut SpillFile, SpillError> {
        if self.spill.is_none() {
            let dir = self
                .config
                .spill_dir
                .as_ref()
                .ok_or(SpillError::NoDirectory)?;
            let file = SpillFile::create(dir).map_err(SpillError::Io)?;
            self.spill = Some(file);
        }
        Ok(self.spill.as_mut().expect("the file is there"))
    }

    /// One line out of a block, decoded if need be.
    fn line_from_block(&self, index: usize, line: usize) -> Cow<'_, Line> {
        let Some(block) = self.blocks.get(index) else {
            return Cow::Owned(Line::blank(0));
        };
        let serial = block.serial;
        // The row is **copied out** of the block: the counter says how many
        // rows have been copied, and a copy of a million lines that copies
        // every row is a copy that costs twice.
        self.clones
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        // The least-recently-used block is at the front; a hit moves it to the
        // back so a short reverse scan across several blocks keeps all of them.
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(position) = cache.iter().position(|(cached, _)| *cached == serial) {
                let entry = cache.remove(position).expect("cache position exists");
                let found = entry.1.get(line).cloned();
                cache.push_back(entry);
                return match found {
                    Some(line) => Cow::Owned(line),
                    None => {
                        self.set_note(
                            "the scrollback block holds fewer lines than it says".to_string(),
                        );
                        Cow::Owned(Line::blank(0))
                    }
                };
            }
        }

        let decoded = self.decode_block(index);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        match decoded {
            Some(lines) => {
                let out = lines.get(line).cloned();
                cache.push_back((serial, lines));
                while cache.len() > 6 {
                    cache.pop_front();
                }
                match out {
                    Some(l) => Cow::Owned(l),
                    None => {
                        self.set_note(
                            "the scrollback block holds fewer lines than it says".to_string(),
                        );
                        Cow::Owned(Line::blank(0))
                    }
                }
            }
            None => {
                self.set_note(
                    "a line of the scrollback could not be read back; the row is empty".to_string(),
                );
                Cow::Owned(Line::blank(0))
            }
        }
    }

    /// Decodes a block into its lines.
    fn decode_block(&self, index: usize) -> Option<Vec<Line>> {
        let block = self.blocks.get(index)?;
        let bytes = match &block.payload {
            Payload::Memory(bytes) => bytes.clone(),
            Payload::Spilled { offset, len } => {
                let spill = self.spill.as_ref()?;
                match spill.read(*offset, *len) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        self.set_note(format!("the scrollback file could not be read: {e}"));
                        return None;
                    }
                }
            }
        };
        match decode_stored(&bytes, self.config.codec) {
            Ok(lines) => Some(lines),
            Err(e) => {
                self.set_note(format!("the scrollback file could not be read: {e}"));
                None
            }
        }
    }

    /// The place the walk starts at, for the row at `index`.
    ///
    /// The three kinds of line live in three places: the compressed blocks
    /// (oldest), the block being filled and the hot lines (newest). The walk
    /// starts in the right one.
    fn start_where(&self, index: usize) -> Where {
        let total = self.total;
        if index >= total {
            return Where::Done;
        }
        let hot_len = self.hot.len();
        let builder_len = self.builder.len();
        let hot_start = total - hot_len;
        let builder_start = hot_start - builder_len;
        if index >= hot_start {
            Where::Hot(index - hot_start)
        } else if index >= builder_start {
            Where::Builder(index - builder_start)
        } else {
            // The blocks: the one that holds the index, found by the tree.
            match self.locate_in_blocks(index) {
                Some((position, within)) => Where::Block {
                    index: position,
                    within,
                },
                None => Where::Done,
            }
        }
    }

    /// The place the walk comes to next.
    fn next_where(&self, at: Where) -> Where {
        match at {
            Where::Hot(i) => {
                if i == 0 {
                    self.after_hot()
                } else {
                    Where::Hot(i - 1)
                }
            }
            Where::Builder(i) => {
                if i == 0 {
                    self.after_builder()
                } else {
                    Where::Builder(i - 1)
                }
            }
            Where::Block { index, within } => {
                let skip = self.blocks[index].skip as usize;
                if within > skip {
                    Where::Block {
                        index,
                        within: within - 1,
                    }
                } else if index == 0 {
                    Where::Done
                } else {
                    let previous = &self.blocks[index - 1];
                    Where::Block {
                        index: index - 1,
                        within: previous.lines as usize - 1,
                    }
                }
            }
            Where::Done => Where::Done,
        }
    }

    /// The next place to read from, after the hot area.
    fn after_hot(&self) -> Where {
        if !self.builder.is_empty() {
            return Where::Builder(self.builder.len() - 1);
        }
        self.blocks
            .back()
            .map(|b| Where::Block {
                index: self.blocks.len() - 1,
                within: b.lines as usize - 1,
            })
            .unwrap_or(Where::Done)
    }

    /// The next place to read from, after the block being filled.
    fn after_builder(&self) -> Where {
        self.blocks
            .back()
            .map(|b| Where::Block {
                index: self.blocks.len() - 1,
                within: b.lines as usize - 1,
            })
            .unwrap_or(Where::Done)
    }

    /// The rows of the history, **newest first**, from `hi` down to `lo`
    /// (both inclusive), each handed to `f` **by reference**.
    ///
    /// ## Why this and not a row at a time
    ///
    /// The rows of a selection and the rows a command list reads are
    /// **consecutive**, and a row at a time is a lookup per row — and a lookup
    /// that has to decode the block the row is in decodes it again for the
    /// next row unless the cache happens to hold it. This walk goes through
    /// the rows **once**, decoding each block **once**, and it hands the rows
    /// over **by reference** so that a copy of a million lines does not copy a
    /// million rows twice.
    ///
    /// The **index** of each row is handed over as well: it is the row's
    /// place in the history, counted from the oldest, and it is what the
    /// caller needs to name the row.
    pub fn for_each_row_rev(&self, hi: usize, lo: usize, mut f: impl FnMut(usize, &Line)) {
        self.for_each_row_rev_until(hi, lo, |rel, line| {
            f(rel, line);
            true
        });
    }

    /// The rows of the history, **newest first**, from `hi` down to `lo`
    /// (both inclusive), and the walk **stops** when the closure says so.
    ///
    /// The closure answers `false` to stop the walk. A **bounded** copy needs
    /// it: the walk that reads the rows of a selection must stop as soon as
    /// the size passes the limit, and a walk that went on would decode every
    /// block of the history — the very cost the bound exists to avoid.
    ///
    /// The rows are handed over **by reference**, exactly as
    /// [`Scrollback::for_each_row_rev`] hands them over.
    pub fn for_each_row_rev_until(
        &self,
        hi: usize,
        lo: usize,
        mut f: impl FnMut(usize, &Line) -> bool,
    ) {
        let mut rel = hi;
        let mut at = self.start_where(hi);
        // The block being read, decoded — held while the walk is inside it.
        let mut decoded: Option<(usize, Vec<Line>)> = None;
        loop {
            if rel < lo {
                break;
            }
            let keep_going = match at {
                Where::Hot(i) => match self.hot.get(i) {
                    Some(line) => f(rel, line),
                    None => true,
                },
                Where::Builder(i) => match self.builder.get(i) {
                    Some(line) => f(rel, line),
                    None => true,
                },
                Where::Block { index, within } => {
                    if decoded.as_ref().map(|(p, _)| *p) != Some(index) {
                        decoded = Some((index, self.decode_block(index).unwrap_or_default()));
                    }
                    match decoded.as_ref().and_then(|(_, lines)| lines.get(within)) {
                        Some(line) => f(rel, line),
                        None => true,
                    }
                }
                Where::Done => break,
            };
            if !keep_going {
                break;
            }
            if rel == 0 {
                break;
            }
            rel -= 1;
            at = self.next_where(at);
        }
    }

    /// Records the last fault.
    fn set_note(&self, note: String) {
        *self.note.lock().unwrap_or_else(|e| e.into_inner()) = Some(note);
    }
}

/// Where the next line of a [`RevFrom`] comes from.
///
/// The three kinds of line live in three places, and the iterator walks them
/// newest first: the hot lines, then the block being filled, then the
/// compressed blocks from the newest to the oldest.
#[derive(Clone, Copy, Debug)]
enum Where {
    /// A hot line, counted from the front of the hot area.
    Hot(usize),
    /// A line of the block being filled, counted from its front.
    Builder(usize),
    /// A line of a compressed block: the block's index and the line's index
    /// **inside** the block (the skipped lines included, because the block's
    /// own encoding keeps them).
    Block { index: usize, within: usize },
    /// Nothing is left.
    Done,
}

/// The lines of a scrollback, **newest first** — see [`Scrollback::iter_rev_from`].
pub struct RevFrom<'a> {
    /// The scrollback the lines come from.
    sb: &'a Scrollback,
    /// Where the next line comes from.
    at: Where,
}

impl<'a> RevFrom<'a> {
    /// The iterator that starts at `index` and walks down to the oldest line.
    fn new(sb: &'a Scrollback, index: usize) -> Self {
        RevFrom {
            sb,
            at: sb.start_where(index),
        }
    }
}

impl<'a> Iterator for RevFrom<'a> {
    type Item = Cow<'a, Line>;

    fn next(&mut self) -> Option<Cow<'a, Line>> {
        let sb = self.sb;
        let at = self.at;
        let line = match at {
            Where::Hot(i) => Cow::Borrowed(sb.hot.get(i)?),
            Where::Builder(i) => Cow::Borrowed(sb.builder.get(i)?),
            Where::Block { index, within } => sb.line_from_block(index, within),
            Where::Done => return None,
        };
        self.at = sb.next_where(at);
        Some(line)
    }
}

/// Re-lays a sequence of rows at `width`.
///
/// The rows are read in **groups** — the rows of one logical line, joined by
/// the `wrapped` flag — and each group is laid out by the same function the
/// **screen** uses (`crate::grid::relay_group`), so the history and the
/// screen cannot disagree about where a line breaks.
fn relay_rows(rows: &[Line], width: u16) -> Vec<Line> {
    let mut out = Vec::with_capacity(rows.len());
    let mut i = 0;
    while i < rows.len() {
        let mut group_len = 1;
        while rows[i + group_len - 1].wrapped && i + group_len < rows.len() {
            group_len += 1;
        }
        out.extend(crate::grid::relay_group(
            &rows[i..i + group_len],
            width as usize,
            0,
        ));
        i += group_len;
    }
    out
}

/// Takes the first **group** of rows out of a queue.
///
/// A group is the rows of one logical line: the first row's `wrapped` flag
/// says that the next row continues it, and so on until a row that does not.
fn take_group(rows: &mut VecDeque<Line>) -> Vec<Line> {
    let mut group = Vec::new();
    while let Some(row) = rows.pop_front() {
        let continues = row.wrapped;
        group.push(row);
        if !continues {
            break;
        }
    }
    group
}

/// The bytes one [`Line`] holds.
fn line_bytes(line: &Line) -> usize {
    let mut total = line.cells.capacity() * std::mem::size_of::<Cell>();
    total += line.extras.capacity() * std::mem::size_of::<crate::grid::LineExtra>();
    for extra in &line.extras {
        if let Some(cluster) = &extra.cluster {
            total += cluster.len();
        }
    }
    // The two `Vec`s' own headers.
    total += 2 * std::mem::size_of::<Vec<u8>>();
    total
}

// ─────────────────────────────────────────────────────────────────────────────
// The block format
// ─────────────────────────────────────────────────────────────────────────────

/// The format of a block. A block that does not carry it is refused.
///
/// **Version 2** added the hyperlink ids (`OSC 8`): a link that is lost when
/// the history is compressed is a link that stops working the moment the row
/// is old enough to be packed, and the person scrolling back is exactly the
/// person who clicks a link.
///
/// **Version 3** added the **trailing run**: the cells at the end of a line
/// that are blank with the block's default style are written as a **count**
/// instead of one byte each.
///
/// The reason is a measurement, and it is the same one the
/// `parse_10mb` benchmark gave: the encoder wrote **one byte per cell** of a
/// line, and a line of a 200-column terminal holds 200 cells whatever the
/// program printed on it. A build log that prints forty characters per line
/// therefore wrote **200 bytes** for forty characters of text, and the
/// deflate that follows had five times the work it needed.
///
/// The bytes are the same line: the run holds cells that the old format
/// wrote as `CELL_DEFAULT_BLANK`, and the decoder gives them back exactly
/// what that flag gave back — a cell with the terminal's default colours.
const BLOCK_FORMAT: u8 = 4;

/// The cell's width: two bits.
const CELL_WIDTH_MASK: u8 = 0b0000_0011;
/// The cell carries an index into the line's extras.
const CELL_HAS_EXTRA: u8 = 0b0000_0100;
/// The cell is a blank with the default style — one byte is the whole cell.
const CELL_DEFAULT_BLANK: u8 = 0b0000_1000;
/// The cell's style is the block's default.
const CELL_DEFAULT_STYLE: u8 = 0b0001_0000;
/// The cell's style follows the cell, in full.
const CELL_INLINE_STYLE: u8 = 0b0010_0000;
/// The cell's character is a space.
const CELL_SPACE: u8 = 0b0100_0000;

/// The line continues in the next one.
const LINE_WRAPPED: u8 = 0b0000_0001;
/// The line was pushed because of a reflow.
const LINE_FROM_REFLOW: u8 = 0b0000_0010;
/// The line carries `OSC 133` marks.
const LINE_HAS_MARKS: u8 = 0b0000_0100;

/// The style of a cell: the colours and the attributes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Style {
    fg: Color,
    bg: Color,
    attrs: CellAttrs,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::NONE,
        }
    }
}

/// A signed number as an unsigned one, so that a small negative number stays
/// small: `-1` becomes `1`, `1` becomes `2`, `-2` becomes `3`.
fn zigzag(value: i32) -> u64 {
    ((value << 1) ^ (value >> 31)) as u32 as u64
}

/// The other half of [`zigzag`].
fn unzigzag(value: u64) -> i32 {
    let value = value as u32;
    ((value >> 1) as i32) ^ -((value & 1) as i32)
}

/// A byte writer with the two primitives the format needs.
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    /// One byte.
    fn byte(&mut self, b: u8) {
        self.bytes.push(b);
    }

    /// A little-endian `u16`.
    fn u16(&mut self, v: u16) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    /// A LEB128 number.
    fn varint(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.bytes.push(byte);
                return;
            }
            self.bytes.push(byte | 0x80);
        }
    }

    /// Raw bytes.
    fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}

/// A byte reader with the same primitives.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, at: 0 }
    }

    fn byte(&mut self) -> Result<u8, DecodeError> {
        let b = *self.bytes.get(self.at).ok_or(DecodeError::Truncated)?;
        self.at += 1;
        Ok(b)
    }

    fn u16(&mut self) -> Result<u16, DecodeError> {
        let slice = self
            .bytes
            .get(self.at..self.at + 2)
            .ok_or(DecodeError::Truncated)?;
        self.at += 2;
        Ok(u16::from_le_bytes([slice[0], slice[1]]))
    }

    fn varint(&mut self) -> Result<u64, DecodeError> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift > 63 {
                return Err(DecodeError::Format("the number is too long".to_string()));
            }
        }
    }

    fn raw(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let slice = self
            .bytes
            .get(self.at..self.at + len)
            .ok_or(DecodeError::Truncated)?;
        self.at += len;
        Ok(slice)
    }

    /// How many bytes are left before the end of the block.
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.at)
    }
}

/// Writes a colour.
fn write_color(w: &mut Writer, c: Color) {
    match c {
        Color::Default => w.byte(0),
        Color::Indexed(i) => {
            w.byte(1);
            w.byte(i);
        }
        Color::Rgb(r, g, b) => {
            w.byte(2);
            w.byte(r);
            w.byte(g);
            w.byte(b);
        }
    }
}

/// Reads a colour.
fn read_color(r: &mut Reader<'_>) -> Result<Color, DecodeError> {
    match r.byte()? {
        0 => Ok(Color::Default),
        1 => Ok(Color::Indexed(r.byte()?)),
        2 => Ok(Color::Rgb(r.byte()?, r.byte()?, r.byte()?)),
        other => Err(DecodeError::Format(format!("{other} is not a colour"))),
    }
}

/// Writes a style.
fn write_style(w: &mut Writer, s: &Style) {
    write_color(w, s.fg);
    write_color(w, s.bg);
    w.u16(s.attrs.bits());
}

/// Reads a style.
fn read_style(r: &mut Reader<'_>) -> Result<Style, DecodeError> {
    Ok(Style {
        fg: read_color(r)?,
        bg: read_color(r)?,
        attrs: CellAttrs::from_bits(r.u16()?),
    })
}

/// Encodes a block of lines into bytes.
///
/// ## The two walks
///
/// The format needs three things before it can write a single cell: the
/// **default** style (the one most of the block's cells carry), the **table**
/// of the styles that are not the default, and the index of each style in
/// that table. An earlier version of this function walked the block's cells
/// **three times** — once to count the styles, once to build the table, once
/// to write — and each of the first two walks asked a **linear** question
/// ("is this style already in the table?") **once per cell**.
///
/// Measured on the `parse_10mb` benchmark: the encoder was **1179
/// ms** of a 2102 ms run, and the three parts were 386 ms (the counting
/// walk), 262 ms (the table walk) and 526 ms (the writing walk). The count is
/// the honest reason this function was rewritten: a block of 256 lines of 200
/// columns is 51 200 cells, and each of them asked a question whose answer
/// was a walk over a vector.
///
/// So the walks are now:
///
/// * **one** walk that counts the styles, remembers their order and finds
///   each line's **trailing run** ([`StyleCounts`]);
/// * **one** walk that writes — and it writes the cells the run does not
///   cover.
///
/// The default is still the most frequent style (the last of several equally
/// frequent ones, which is what `max_by_key` chose) and the table is still
/// the distinct non-default styles in the order they were first seen, capped
/// at 254.
fn encode_block(lines: &[Line], codec: Codec) -> Vec<u8> {
    // The **default** style, the **table** of the others, and each line's
    // trailing run, from one walk.
    let styles = StyleCounts::of(lines);
    let default = styles.default_style();
    let mut table = styles.table(default);

    let mut w = Writer::default();
    w.byte(BLOCK_FORMAT);
    write_style(&mut w, &default);

    w.varint(table.styles.len() as u64);
    for style in &table.styles {
        write_style(&mut w, style);
    }

    for (line, &written) in lines.iter().zip(styles.written.iter()) {
        // The line's header.
        //
        // The **trailing run**: the cells at the end of the line that are
        // plain blanks are written as a count and not one byte each. A line
        // of a 200-column terminal holds 200 cells whatever the program
        // printed on it, and the padding is the same blank cell over and
        // over — which is exactly what a run is for.
        w.varint(line.cells.len() as u64);
        w.varint(written as u64);
        let mut flags = 0u8;
        if line.wrapped {
            flags |= LINE_WRAPPED;
        }
        if line.from_reflow {
            flags |= LINE_FROM_REFLOW;
        }
        if !line.marks().is_empty() {
            flags |= LINE_HAS_MARKS;
        }
        w.byte(flags);

        // The `OSC 133` marks (format version 4). A row without marks costs
        // **nothing**: the flag is not set and the fields are not written.
        if flags & LINE_HAS_MARKS != 0 {
            let marks = line.marks();
            w.byte(u8::from(marks.prompt));
            w.byte(u8::from(marks.output));
            w.byte(u8::from(marks.command_col.is_some()));
            if let Some(col) = marks.command_col {
                w.varint(u64::from(col));
            }
            w.byte(u8::from(marks.exit.is_some()));
            if let Some(exit) = marks.exit {
                w.varint(zigzag(exit));
            }
        }

        // The extras: only the ones that carry a cluster.
        //
        // The count is taken first and the entries are written in a **second**
        // walk over the same few extras, rather than collected into a `Vec`:
        // the format wants the count before the entries, and a `Vec` per line
        // is an allocation per line of the history.
        let cluster_count = line.extras.iter().filter(|e| e.cluster.is_some()).count();
        w.varint(line.extras.len() as u64);
        w.varint(cluster_count as u64);
        for (index, extra) in line.extras.iter().enumerate() {
            if let Some(cluster) = extra.cluster.as_deref() {
                w.varint(index as u64);
                w.varint(cluster.len() as u64);
                w.raw(cluster.as_bytes());
            }
        }

        // The hyperlink ids (`OSC 8`). A link that is lost when the history is
        // packed is a link that stops working the moment the row is old
        // enough to be a block — and the person scrolling back is exactly the
        // person who clicks a link.
        let link_count = line.extras.iter().filter(|e| e.link.is_some()).count();
        w.varint(link_count as u64);
        for (index, extra) in line.extras.iter().enumerate() {
            if let Some(id) = extra.link {
                w.varint(index as u64);
                w.varint(u64::from(id));
            }
        }

        // The cells.
        //
        // The **default** style is the common case — most of a line is either
        // blank or a default-coloured character — and a cell of the default
        // style needs **no lookup at all**: it is not in the table, it is not
        // written inline, and the only question about it is whether it is the
        // default. So the table is consulted only for the cells that are not
        // of the default style, and the lookup is a walk over a table that
        // holds a handful of styles.
        //
        // The **trailing run** is not written here: the cells it covers are
        // the ones after `written`, and they are counted in the header.
        for cell in &line.cells[..written] {
            let style = Style {
                fg: cell.fg(),
                bg: cell.bg(),
                attrs: cell.attrs(),
            };
            let is_default = style == default;
            let blank = is_plain_default(cell);
            let mut flags = match cell.width() {
                CellWidth::Continuation => 0u8,
                CellWidth::Normal => 1,
                CellWidth::Wide => 2,
            };
            if cell.extra().is_some() {
                flags |= CELL_HAS_EXTRA;
            }
            if blank {
                flags |= CELL_DEFAULT_BLANK;
            }
            // The style's index in the table — and the two answers that are
            // not an index: the **default** style (which the block names
            // once) and a style the table could not hold (which follows the
            // cell in full).
            let table_index = if is_default {
                None
            } else {
                table.index_of(&style)
            };
            let inline = !blank && !is_default && table_index.is_none();
            if !blank && is_default {
                flags |= CELL_DEFAULT_STYLE;
            }
            if inline {
                flags |= CELL_INLINE_STYLE;
            }
            if cell.ch() == ' ' {
                flags |= CELL_SPACE;
            }
            w.byte(flags);
            if cell.extra().is_some() {
                w.varint(u64::from(cell.extra().unwrap_or(0)));
            }
            if inline {
                write_style(&mut w, &style);
            } else if let Some(index) = table_index {
                w.byte(index);
            }
            if !blank && cell.ch() != ' ' {
                let mut buf = [0u8; 4];
                let text = cell.ch().encode_utf8(&mut buf);
                w.varint(text.len() as u64);
                w.raw(text.as_bytes());
            }
        }
    }
    codec.compress(&w.bytes)
}

/// Whether a cell is a **plain blank** — a space with the terminal's default
/// colours, of the normal width, with no extra.
///
/// ## Why this is not "the block's default style"
///
/// An earlier version of the encoder marked a cell as `CELL_DEFAULT_BLANK`
/// when its style was the **block's** default style, and the decoder gave
/// such a cell back with the **terminal's** default colours. The two are the
/// same in a terminal whose output is mostly uncoloured text — and they are
/// **not** the same in a terminal whose output has a background colour: the
/// block's default style would be "white on blue", every blank cell of the
/// block would be marked as a default blank, and the blue would be **lost**
/// on the way back.
///
/// So the rule is the cell's own: a cell is a plain blank when it is
/// [`Cell::default`], and the decoder's answer is then exactly the cell that
/// went in. The block's default style keeps its own meaning — the style a
/// cell carries when the format writes `CELL_DEFAULT_STYLE` — and the two
/// are independent.
fn is_plain_default(cell: &Cell) -> bool {
    cell.ch() == ' '
        && !cell.is_continuation()
        && !cell.is_wide()
        && cell.extra().is_none()
        && cell.fg() == Color::Default
        && cell.bg() == Color::Default
        && cell.attrs() == CellAttrs::NONE
}

/// The styles of a block: how many cells carry each of them, and in which
/// order the styles were first seen.
///
/// ## Why this is a type and not three loops
///
/// The encoder needs the same question answered three times — "how often does
/// this style occur?", "is this style in the table?", "what is its index?" —
/// and an earlier version of the encoder asked it with a **linear walk** once
/// per cell of the block. The answer is a table, so the table is the type.
///
/// ## The order is the format's
///
/// The table of styles is written in the order the styles were **first seen**
/// in the block, and the default style is the one that occurs most often —
/// with the **last** of several equally frequent ones, because that is what
/// `Iterator::max_by_key` returns and the bytes of an existing block depend
/// on it. Both rules are kept exactly.
struct StyleCounts {
    /// The distinct styles, in the order they were first seen.
    order: Vec<Style>,
    /// How many cells carry each style of `order`.
    counts: Vec<u32>,
    /// The index of the style the last cell carried.
    ///
    /// The cache that makes the common case one comparison: a run of cells
    /// of the same style — which is what a terminal's output is — is the
    /// normal case, and a **hash** is slower than the comparison it replaces
    /// when the table holds a handful of styles. Measured on the
    /// `parse_10mb` benchmark: a hash lookup per cell made the encoder
    /// **14 ms slower** than the linear walk it replaced (175 ms against
    /// 161 ms), because a block of a terminal's output holds a handful of
    /// styles and not two hundred.
    last: Option<usize>,
    /// For each line: the number of cells that are written one by one.
    ///
    /// The rest of the line is the **trailing run** — the plain blanks at
    /// its end, which the format writes as a count.
    written: Vec<usize>,
}

impl StyleCounts {
    /// The styles of a block of lines.
    fn of(lines: &[Line]) -> Self {
        let mut counts = StyleCounts {
            order: Vec::new(),
            counts: Vec::new(),
            last: None,
            written: Vec::with_capacity(lines.len()),
        };
        for line in lines {
            // The **trailing run**: the number of cells that are written one
            // by one. It is found while counting, because the count walk
            // visits every cell anyway — and a second walk over the padding
            // would cost more than the run saves.
            let mut used = 0usize;
            for (index, cell) in line.cells.iter().enumerate() {
                counts.add(Style {
                    fg: cell.fg(),
                    bg: cell.bg(),
                    attrs: cell.attrs(),
                });
                if !is_plain_default(cell) {
                    used = index + 1;
                }
            }
            counts.written.push(used);
        }
        counts
    }

    /// Counts one cell's style.
    fn add(&mut self, style: Style) {
        if let Some(index) = self.last {
            if self.order[index] == style {
                self.counts[index] += 1;
                return;
            }
        }
        let index = match self.order.iter().position(|s| *s == style) {
            Some(index) => index,
            None => {
                let index = self.order.len();
                self.order.push(style);
                self.counts.push(0);
                index
            }
        };
        self.counts[index] += 1;
        self.last = Some(index);
    }

    /// The style most of the block's cells carry.
    ///
    /// The **last** of several equally frequent ones — `max_by_key`'s rule,
    /// which the bytes of an existing block depend on.
    fn default_style(&self) -> Style {
        let mut best = 0usize;
        for (index, count) in self.counts.iter().enumerate() {
            if *count >= self.counts[best] {
                best = index;
            }
        }
        self.order.get(best).copied().unwrap_or_default()
    }

    /// The table of the styles that are **not** the default: the distinct ones
    /// in the order they were first seen, at most 254 of them.
    fn table(&self, default: Style) -> StyleTable {
        let mut styles = Vec::new();
        for style in &self.order {
            if *style == default {
                continue;
            }
            if styles.len() >= 254 {
                break;
            }
            styles.push(*style);
        }
        StyleTable { styles, last: None }
    }
}

/// The table of the styles that are not the default, and the index of each.
struct StyleTable {
    /// The styles, in the order they were first seen.
    styles: Vec<Style>,
    /// The index of the style the last cell carried.
    ///
    /// The same cache as [`StyleCounts::last`]: a run of cells of the same
    /// style is the normal case, and the walk over a handful of styles is
    /// cheaper than a hash.
    last: Option<(Style, Option<u8>)>,
}

impl StyleTable {
    /// The index of a style in the table, or `None` when it is not in it.
    ///
    /// The format writes `0` for "no index", so the first style of the table
    /// is `1` — and a style that is **not** in the table is written in full
    /// after the cell instead. The two are different answers, and a table
    /// that cannot hold the style (it holds at most 254) is the second one.
    fn index_of(&mut self, style: &Style) -> Option<u8> {
        if let Some((last, index)) = self.last {
            if last == *style {
                return index;
            }
        }
        let index = self
            .styles
            .iter()
            .position(|s| s == style)
            .map(|i| i as u8 + 1);
        self.last = Some((*style, index));
        index
    }
}

/// Decodes a block that is **stored** — decompresses it first.
fn decode_stored(bytes: &[u8], codec: Codec) -> Result<Vec<Line>, DecodeError> {
    let raw = codec.decompress(bytes)?;
    decode_block(&raw)
}

/// Decodes a block of lines.
/// The fewest bytes one style takes in the block: two `Color::Default` tags
/// and the attributes' `u16`.
const MIN_STYLE_BYTES: usize = 4;
/// The most cells a line can have: the grid's width is a `u16`.
const MAX_LINE_CELLS: usize = u16::MAX as usize + 1;
/// The most extras a line can have: there is at most one per cell.
const MAX_LINE_EXTRAS: usize = MAX_LINE_CELLS;

/// Decodes a block of lines.
fn decode_block(bytes: &[u8]) -> Result<Vec<Line>, DecodeError> {
    let mut r = Reader::new(bytes);
    let format = r.byte()?;
    if format != BLOCK_FORMAT {
        return Err(DecodeError::Format(format!(
            "the block says {format} and this build writes {BLOCK_FORMAT}"
        )));
    }
    let default = read_style(&mut r)?;
    let table_len = r.varint()? as usize;
    // A corrupt or truncated block can name a huge table; every entry takes at
    // least four bytes, so a count past what is left cannot be real.
    if table_len > r.remaining() / MIN_STYLE_BYTES {
        return Err(DecodeError::Truncated);
    }
    let mut table = Vec::with_capacity(table_len);
    for _ in 0..table_len {
        table.push(read_style(&mut r)?);
    }

    let mut lines = Vec::new();
    while r.at < bytes.len() {
        let cell_count = r.varint()? as usize;
        if cell_count > MAX_LINE_CELLS {
            return Err(DecodeError::Format(
                "a line claims more cells than a row can have".into(),
            ));
        }
        // The cells that are written one by one; the rest of the line is the
        // **trailing run** of blank cells (format version 3).
        let written = r.varint()? as usize;
        if written > cell_count {
            return Err(DecodeError::Format(
                "a line claims more cells than it has".into(),
            ));
        }
        // Each written cell takes at least its flags byte.
        if written > r.remaining() {
            return Err(DecodeError::Truncated);
        }
        let flags = r.byte()?;
        // The `OSC 133` marks (format version 4).
        let mut marks = crate::grid::LineMarks::default();
        if flags & LINE_HAS_MARKS != 0 {
            marks.prompt = r.byte()? != 0;
            marks.output = r.byte()? != 0;
            marks.command_col = if r.byte()? != 0 {
                Some(r.varint()? as u16)
            } else {
                None
            };
            marks.exit = if r.byte()? != 0 {
                Some(unzigzag(r.varint()?))
            } else {
                None
            };
        }
        let extras_len = r.varint()? as usize;
        let cluster_count = r.varint()? as usize;
        if extras_len > MAX_LINE_EXTRAS || extras_len > cell_count {
            return Err(DecodeError::Format(
                "a line claims more extras than it has cells".into(),
            ));
        }
        // Every cluster entry holds at least its index and length varints.
        if cluster_count > r.remaining() / 2 {
            return Err(DecodeError::Truncated);
        }
        let mut extras = vec![crate::grid::LineExtra::default(); extras_len];
        for _ in 0..cluster_count {
            let index = r.varint()? as usize;
            let len = r.varint()? as usize;
            let text = r.raw(len)?;
            if index >= extras.len() {
                return Err(DecodeError::Format(
                    "a cluster points past the end of the line".to_string(),
                ));
            }
            extras[index].cluster = Some(std::str::from_utf8(text)?.into());
        }
        let link_count = r.varint()? as usize;
        // Every link entry holds at least its index and id varints.
        if link_count > r.remaining() / 2 {
            return Err(DecodeError::Truncated);
        }
        for _ in 0..link_count {
            let index = r.varint()? as usize;
            let id = r.varint()? as u32;
            if index >= extras.len() {
                return Err(DecodeError::Format(
                    "a hyperlink points past the end of the line".to_string(),
                ));
            }
            extras[index].link = Some(id);
        }
        let mut cells = Vec::with_capacity(written);
        for _ in 0..written {
            let flags = r.byte()?;
            let width = match flags & CELL_WIDTH_MASK {
                0 => CellWidth::Continuation,
                1 => CellWidth::Normal,
                _ => CellWidth::Wide,
            };
            let extra = if flags & CELL_HAS_EXTRA != 0 {
                Some(r.varint()? as u32)
            } else {
                None
            };
            let mut cell = Cell::default();
            cell.set_width(width);
            cell.set_extra(extra);
            if flags & CELL_DEFAULT_BLANK == 0 {
                let style = if flags & CELL_INLINE_STYLE != 0 {
                    read_style(&mut r)?
                } else if flags & CELL_DEFAULT_STYLE != 0 {
                    default
                } else {
                    let index = r.byte()? as usize;
                    table.get(index.wrapping_sub(1)).copied().ok_or_else(|| {
                        DecodeError::Format("a style index is out of range".into())
                    })?
                };
                cell.set_fg(style.fg);
                cell.set_bg(style.bg);
                cell.set_attrs(style.attrs);
                if flags & CELL_SPACE == 0 {
                    let len = r.varint()? as usize;
                    let text = r.raw(len)?;
                    let ch = std::str::from_utf8(text)?
                        .chars()
                        .next()
                        .ok_or_else(|| DecodeError::Format("a cell holds no character".into()))?;
                    cell.set_ch(ch);
                }
            }
            cells.push(cell);
        }
        // The **trailing run**: the cells the run covers are blank with the
        // terminal's default colours, which is what `CELL_DEFAULT_BLANK` gave
        // back before the run existed.
        cells.resize(cell_count, Cell::default());
        lines.push(Line {
            cells,
            extras,
            marks,
            wrapped: flags & LINE_WRAPPED != 0,
            from_reflow: flags & LINE_FROM_REFLOW != 0,
        });
    }
    Ok(lines)
}

// ─────────────────────────────────────────────────────────────────────────────
// The spill file
// ─────────────────────────────────────────────────────────────────────────────

/// Why a block could not be moved to the spill file.
#[derive(Debug)]
enum SpillError {
    /// No spill directory was configured.
    NoDirectory,
    /// The file could not be created or written.
    Io(std::io::Error),
}

impl std::fmt::Display for SpillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDirectory => f.write_str("no spill directory was configured"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

/// The file a session's old history is written to.
#[derive(Debug)]
struct SpillFile {
    /// Where the file is.
    path: PathBuf,
    /// The file and how much of it is used.
    inner: Mutex<SpillInner>,
}

/// The file and its length.
#[derive(Debug)]
struct SpillInner {
    file: File,
    len: u64,
}

impl SpillFile {
    /// Creates this session's file in `dir`: process id plus a process-wide
    /// serial, with `create_new(true)` so an existing path is never removed or
    /// reused (CODE-B-11).
    fn create(dir: &Path) -> std::io::Result<SpillFile> {
        std::fs::create_dir_all(dir)?;
        loop {
            let serial = NEXT_SPILL_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = dir.join(format!(
                "{SPILL_PREFIX}{}-{serial}{SPILL_SUFFIX}",
                std::process::id()
            ));
            let mut options = OpenOptions::new();
            // `create_new` refuses an existing path: a stale file from a dead
            // process with the same id (or any file we did not create) is left
            // alone, and the next serial is tried instead.
            options.create_new(true).write(true).read(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let file = match options.open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            // The **lock** is what says the file is alive. Without it an orphan
            // could not be told from a file another session is writing to.
            let _ = file.try_lock();
            return Ok(SpillFile {
                path,
                inner: Mutex::new(SpillInner { file, len: 0 }),
            });
        }
    }

    /// Writes `bytes` at the end and says where they went.
    fn write(&self, bytes: &[u8]) -> std::io::Result<(u64, u64)> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let end = inner.len;
        inner.file.seek(SeekFrom::Start(end))?;
        inner.file.write_all(bytes)?;
        let offset = inner.len;
        inner.len += bytes.len() as u64;
        Ok((offset, bytes.len() as u64))
    }

    /// Reads `len` bytes at `offset`.
    fn read(&self, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0u8; len as usize];
        inner.file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl Drop for SpillFile {
    /// Removes the file: the history is the session's, and it goes with it.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Removes the spill files of sessions that are **no longer running**.
///
/// ## Why the lock and not the process id
///
/// The name carries the process id and the session's serial, which is what
/// makes a leftover recognisable to a human. The name is **not** what decides:
/// a process id is reused, and a
/// session that is running is the only thing that can say so. The file is
/// **locked** by the session that owns it, so a file nobody holds is an
/// orphan — on every platform, with no process table and no `unsafe`.
///
/// ## What it does **not** do
///
/// It does not remove a file whose owner is alive, and it does not touch a
/// file that is not one of ours: only the names this module writes are
/// looked at.
pub fn remove_orphans(dir: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return removed;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(SPILL_PREFIX) || !name.ends_with(SPILL_SUFFIX) {
            continue;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        // Nobody holds it: the owner is gone. Somebody holding it means a
        // live session owns it, and the file is left alone.
        if let Ok(()) = file.try_lock() {
            drop(file);
            if std::fs::remove_file(&path).is_ok() {
                removed.push(path);
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line with a few things in it: a wide cell, a cluster, a colour.
    fn a_line(text: &str) -> Line {
        let mut line = Line::blank(text.chars().count().max(1));
        for (i, ch) in text.chars().enumerate() {
            line.set_char(i as u16, ch);
        }
        line
    }

    #[test]
    fn a_block_comes_back_unchanged() {
        let lines = vec![a_line("hello"), a_line("world")];
        let bytes = encode_block(&lines, Codec::None);
        let back = decode_block(&bytes).expect("the block decodes");
        assert_eq!(back, lines);
    }

    #[test]
    fn a_reverse_walk_keeps_a_small_lru_of_decoded_blocks() {
        let mut scrollback = Scrollback::new(ScrollbackConfig {
            limit: 0,
            hot_lines: 0,
            block_lines: 1,
            memory_lines: 0,
            spill_dir: None,
            codec: Codec::None,
        });
        for index in 0..9 {
            scrollback.push(a_line(&format!("row-{index}")));
        }

        let visited = scrollback
            .iter_rev_from(scrollback.len() - 1)
            .take(9)
            .map(|line| line.text(line.visible(16)))
            .collect::<Vec<_>>();
        assert_eq!(visited.len(), 9);
        assert_eq!(
            scrollback.cache.lock().unwrap().len(),
            6,
            "a reverse walk retains the six most recently decoded blocks"
        );
    }

    #[test]
    fn the_compressed_block_comes_back_unchanged() {
        let lines = vec![a_line("hello"), a_line("world")];
        let bytes = encode_block(&lines, Codec::Deflate);
        let back = decode_stored(&bytes, Codec::Deflate).expect("the block decodes");
        assert_eq!(back, lines);
    }

    #[test]
    fn a_block_that_is_not_one_of_ours_is_refused() {
        let bytes = encode_block(&[a_line("x")], Codec::None);
        let mut wrong = bytes.clone();
        wrong[0] = 99;
        assert!(matches!(decode_block(&wrong), Err(DecodeError::Format(_))));
    }

    /// A block header whose counts are `u64::MAX` must be refused before any
    /// of them is used as an allocation size (CODE-B-12).
    #[test]
    fn a_corrupt_block_with_a_huge_count_is_refused_without_allocating() {
        let mut base = Writer::default();
        base.byte(BLOCK_FORMAT);
        write_style(&mut base, &Style::default());

        // A huge style table count: `Vec::with_capacity(table_len)`.
        let mut table = base.bytes.clone();
        table.extend_from_slice(&[0xff; 9]);
        table.push(0x01);
        assert!(
            decode_stored(&table, Codec::None).is_err(),
            "a huge style table count was accepted"
        );

        // A huge cell count: `Vec::with_capacity(cell_count)` and the resize.
        let mut cells = base.bytes.clone();
        cells.push(0); // no styles in the table
        cells.extend_from_slice(&[0xff; 9]);
        cells.push(0x01); // cell_count = u64::MAX
        cells.push(0); // written
        cells.push(0); // flags
        cells.push(0); // extras_len
        cells.push(0); // cluster_count
        cells.push(0); // link_count
        assert!(
            decode_stored(&cells, Codec::None).is_err(),
            "a huge cell count was accepted"
        );

        // A huge extras count: `vec![LineExtra::default(); extras_len]`.
        let mut extras = base.bytes.clone();
        extras.push(0); // no styles in the table
        extras.push(1); // cell_count
        extras.push(0); // written
        extras.push(0); // flags
        extras.extend_from_slice(&[0xff; 9]);
        extras.push(0x01); // extras_len = u64::MAX
        extras.push(0); // cluster_count
        extras.push(0); // link_count
        assert!(
            decode_stored(&extras, Codec::None).is_err(),
            "a huge extras count was accepted"
        );
    }

    #[test]
    fn the_block_index_finds_the_slot_that_holds_a_row() {
        // Five slots of different sizes, and every row must be found in the
        // slot that holds it.
        let mut index = BlockIndex::new();
        for size in [10u64, 20, 30, 40, 50] {
            index.push(size);
        }
        assert_eq!(index.prefix(5), 150, "the slots hold 150 lines");
        let mut row = 0u64;
        for (slot, size) in [10u64, 20, 30, 40, 50].iter().enumerate() {
            for _ in 0..*size {
                assert_eq!(
                    index.find_by_order(row),
                    Some(slot),
                    "row {row} is in slot {slot}"
                );
                row += 1;
            }
        }
        assert_eq!(index.find_by_order(150), None, "there is no row 150");
    }

    #[test]
    fn the_block_index_follows_a_slot_that_loses_a_line() {
        let mut index = BlockIndex::new();
        index.push(10);
        index.push(10);
        index.push(10);
        // The oldest block loses five lines: the rows after it move.
        index.add(0, -5);
        assert_eq!(index.prefix(3), 25, "the slots hold 25 lines now");
        assert_eq!(
            index.find_by_order(4),
            Some(0),
            "row 4 is still in the first slot"
        );
        assert_eq!(
            index.find_by_order(5),
            Some(1),
            "and row 5 is in the second one"
        );
    }
}
