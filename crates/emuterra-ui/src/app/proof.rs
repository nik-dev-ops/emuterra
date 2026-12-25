use super::*;

/// What `--zoom-verify` measured, read back after the zoom settled.
///
/// A **named struct** and not a six-element tuple: the caller prints four of the six in one
/// line and compares two of them, and a tuple makes "which of these is the ink" a question
/// only the call site can answer. Clippy's `type_complexity` said the same thing.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoomProof {
    /// The font size in points before and after, from the schema's own arithmetic.
    pub before_pt: f32,
    pub after_pt: f32,
    /// The grid's ink, measured by a renderer that genuinely **was** at `before_pt`.
    pub ink_before: u64,
    /// And by one at `after_pt`, over the same shell output.
    pub ink_after: u64,
    /// The grid's size before and after, which is the proof it was resized.
    pub cells_before: (u16, u16),
    pub cells_after: (u16, u16),
    /// The **menu bar's** pixels, before and after: `(differing, compared)`.
    ///
    /// The third question the zoom answers, and the one only a surface can answer: the chrome's
    /// size is `ui.chrome_font_pt` and nothing else, so a zoom must leave the menus **exactly**
    /// where they were. `0` differing pixels over the whole band is the claim; anything else is
    /// a defect, measured rather than asserted.
    pub chrome_band: (u64, u64),
    /// Which character the atlas question is about, and what the cache held for it **before**.
    pub probe: AtlasProbe,
    pub atlas_before: emuterra_termgpu::AtlasEntry,
    /// Every entry the cache holds for it **after**, as stored — and the size the renderer is
    /// now drawing at, in quarter pixels.
    pub atlas_after: Vec<emuterra_termgpu::AtlasEntry>,
    pub size_q: u16,
}
impl ZoomProof {
    /// The cell-area ratio the two sizes imply.
    ///
    /// Glyphs that grew with the cell cover more of it, so the ink *might* grow by roughly
    /// this — and **printed as information only**, because it did not and cannot: measured, a
    /// correct build gives `1.07x` against `1.21x` and a **stale** atlas gives `1.12x`, because
    /// an old bitmap stretched into a bigger cell covers more of it than one re-rasterised.
    pub fn area_ratio(&self) -> f64 {
        let step = f64::from(self.after_pt) / f64::from(self.before_pt);
        step * step
    }

    /// The ink's actual ratio. Information, not a verdict — see [`Self::area_ratio`].
    pub fn ink_ratio(&self) -> f64 {
        if self.ink_before == 0 {
            0.0
        } else {
            self.ink_after as f64 / self.ink_before as f64
        }
    }

    /// Whether the glyphs were re-rasterised at the new size, **asked of the atlas**.
    ///
    /// Two exact comparisons and no fitted number, because the cache can answer this exactly:
    ///
    /// 1. the cache holds an entry for this character at **exactly** the size the renderer is
    ///    now drawing at (quarter pixels), and
    /// 2. that entry's bitmap is **taller** than the one the same character had before.
    ///
    /// ## Why not the ink
    ///
    /// Measured, and the reason this is a separate function: with a **stale** atlas — `GlyphKey`
    /// given a `Hash`/`PartialEq` that ignores `size`, which is the defect
    /// `Renderer::set_font_size`'s own doc describes — the ink check printed `1.12x ->
    /// re-rasterised` and **exited 0**, while a correct build printed `1.07x -> NOT
    /// re-rasterised`. A bitmap stretched into a bigger cell covers *more* of it than one
    /// rasterised at the new size, so the defect scores higher and no threshold separates them.
    ///
    /// ## Why "taller" and not "taller by roughly the zoom factor"
    ///
    /// Because a ratio needs a tolerance, and a tolerance is a number fitted to this machine's
    /// font. Strict growth is exact and it is the whole difference: an old bitmap handed back is
    /// the **same** height. The ratio of the two heights is printed beside the zoom step, so the
    /// claim "roughly the zoom factor" is visible without being a gate.
    pub fn glyphs_were_rasterised(&self) -> bool {
        atlas_says_rasterised(
            self.probe,
            self.atlas_before,
            &self.atlas_after,
            self.size_q,
        )
    }

    /// Whether the grid was resized: a bigger cell in the same window holds **fewer** cells.
    pub fn grid_shrank(&self) -> bool {
        self.cells_after.0 < self.cells_before.0 || self.cells_after.1 < self.cells_before.1
    }

    /// Whether the **chrome** stayed where it was.
    ///
    /// A band of **zero** compared pixels counts as "it did not stay": there was nothing to
    /// look at, and "the menu bar did not move" is not a thing that can be said about a band
    /// that was never read.
    pub fn chrome_stayed(&self) -> bool {
        self.chrome_band.0 == 0 && self.chrome_band.1 > 0
    }

    /// Whether every part of the zoom is proven.
    pub fn is_complete(&self) -> bool {
        self.glyphs_were_rasterised() && self.grid_shrank() && self.chrome_stayed()
    }
}

/// Which character, in which face, the zoom proof is asking the atlas about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasProbe {
    pub face: emuterra_termgpu::FaceId,
    pub ch: char,
}

/// Whether the atlas holds this character **at the size the renderer is now drawing at**,
/// with a bitmap taller than the one it had before.
///
/// Pure, and pure on purpose: it is the only part of `--zoom-verify` that decides anything, so
/// it is the part a test can reach without a device, and a check that needs a GPU to be
/// questioned is a check nobody questions. Everything it is given is a **number or an enum** —
/// the renderer is not in scope here, which is what makes the four cases below expressible.
pub fn atlas_says_rasterised(
    probe: AtlasProbe,
    before: emuterra_termgpu::AtlasEntry,
    after: &[emuterra_termgpu::AtlasEntry],
    size_q: u16,
) -> bool {
    let _ = probe;
    match after.iter().find(|e| e.size_q == size_q) {
        Some(now) => now.height_px > before.height_px,
        // The size is **absent**, which is the stale case: the cache never held this glyph at
        // the size now being drawn, so what is on screen is something rasterised earlier.
        None => false,
    }
}

/// The instant a **gallery capture's** status strip shows (`--shot`).
///
/// The capture script sets `TZ=UTC`, so the local conversion cannot put a
/// different hour in the picture on another machine.
pub(super) const SHOT_CLOCK_UNIX: i64 = 1_700_000_000;

/// The **gallery capture** a run asked for (`--shot`).
///
/// A path and a countdown of frames, for the same reason every `--*-verify`
/// mode in this file has one: the frame that is photographed has to be the
/// **settled** one, and a window's first frames include the shell's prompt
/// arriving. The countdown is decremented in `about_to_wait`; the **draw** that
/// follows reads the surface, because the chrome and every grid of the frame are
/// in that function's hands and a second rebuild of them would be a second
/// answer to "what was on the screen".
#[derive(Clone, Debug)]
pub(super) struct Shot {
    pub(super) path: std::path::PathBuf,
    pub(super) frames: u32,
}

/// The two phases of `--scroll-verify`.
///
/// ## Why a proof is a **state** and not a frame counter
///
/// Every other proof here is "draw N frames and read the surface", because what it measures
/// happens **inside** the window. This one does not: the subject is what happens *between* two
/// readbacks, and the person (or `ci/mouse-demo.sh` acting for one) has to scroll back with a
/// wheel and then type a command. A frame counter cannot wait for that, and a proof that
/// started reading before the wheel arrived would measure a window that was never scrolled
/// back — which must not pass.
///
/// Each phase carries its own budget of frames, and running out of it **fails the run**: a
/// proof that times out quietly and exits 0 is a proof of nothing, which is the failure mode
/// every `--*-verify` mode in this file is written against.
pub(super) enum ScrollProof {
    /// Waiting for the shell to have history **and** for the wheel to have moved the view off
    /// the bottom, **and** for the window to have stopped moving ([`Settle`]).
    ///
    /// The second half is the one that cannot be arranged from inside — the wheel comes from
    /// `ci/mouse-demo.sh` — and the third is what makes the readback a **moment** rather than
    /// part of a gesture. `xdotool click 4` is a press and a release, and winit turns each into
    /// its own wheel event, so a three-click script delivers six notches over about a second,
    /// and a readback taken in the middle of it measures a view that is still moving.
    ///
    /// It measured 6 lines back where the six notches were 18, and the last four arrived after
    /// the reading — which is why the condition is now [`Settle`] (the *text* standing still,
    /// with no input in between) rather than a count of frames since the offset last moved.
    Armed { frames: u32 },
    /// The first readback is held. Waiting for output **while scrolled back** — which is the
    /// subject, counted in `unseen_lines`, and is the only number that says the second
    /// readback is of a *later* moment.
    ///
    /// **Boxed** because the alternative is a 256-byte enum on the stack of every frame that
    /// has no proof armed (`clippy::large_enum_variant`), for one allocation in a mode that runs
    /// once per CI job.
    Held(Box<HeldReadback>),
}

/// The two settle waits of `--zoom-verify`, and why one enum and not a pair of fields.
///
/// ## What it replaced, and what was measured
///
/// The zoom's ink was read one **second** after the resize (`u32::from(self.max_fps)` frames),
/// which is a *guess* about how long a shell needs to repaint. The runs disagreed with each
/// other: `grid ink 2340 -> 2498`, `2237 -> 2498`, `2236 -> 2613`, and the ratio sometimes fell
/// below the bar (`ink grew 1.07x and the cell area grew 1.21x -> NOT re-rasterised`) on a
/// window whose atlas was perfectly correct. The two readings were of **different screens**:
/// one was taken while the shell was still repainting.
///
/// So each reading is now gated on [`Settle`], and the `u32` is a **budget for the wait**
/// rather than the wait itself — it runs out and the run refuses, instead of reading a
/// screen mid-transition and reporting it as a measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ZoomSettle {
    /// Waiting to measure the ink **before** the zoom, so the reading is of a still screen
    /// rather than of the shell's banner arriving line by line. `until` is when the run gives
    /// up on it — see [`TerminalApp::zoom_readback_deadline`].
    Before { until: std::time::Instant },
    /// Waiting to measure it **after**: a resize clears a pty-backed grid until the shell
    /// redraws, so the first turns after it are a blank grid and not a bigger font.
    After { until: std::time::Instant },
}

/// The files the **session presets** need.
///
/// One struct and not four arguments: the four paths travel together to every
/// operation, and a call that could swap two of them compiles.
pub(crate) struct PresetPaths {
    /// The presets file — beside the bookmarks file.
    pub(crate) presets: std::path::PathBuf,
    /// The bookmarks file.
    pub(crate) bookmarks: std::path::PathBuf,
    /// The ssh config.
    pub(crate) ssh_config: std::path::PathBuf,
    /// The settings file.
    pub(crate) settings: std::path::PathBuf,
}

/// What phase one hands to phase two.
///
/// A struct and not six fields of the variant because it travels to one function as a whole,
/// and a six-argument call is a call whose arguments can be swapped without the compiler
/// noticing: `rect` and `rows` are both about the same rectangle, and swapping them compiles.
pub(super) struct HeldReadback {
    pub(super) frames: u32,
    pub(super) before: emuterra_termcore::Snapshot,
    pub(super) chrome: emuterra_termgpu::pipeline::Chrome,
    /// The part of the terminal band that comes from the **scrollback**, in window pixels.
    ///
    /// Not the whole band, and the reason is arithmetic rather than caution: the view is
    /// only `viewport_top` lines deep, so the rows below it show the **live screen**, which
    /// *must* change when output arrives. Comparing the whole band would then fail for a
    /// correct window, and a proof that fails on correct behaviour teaches people to
    /// ignore it.
    pub(super) rect: (u32, u32, u32, u32),
    /// How many rows that rect covers, and how deep the view was when it was measured.
    pub(super) rows: usize,
    pub(super) viewport_top: usize,
    /// The text of the first visible row, kept so the verdict can **name the line**.
    ///
    /// The pixel count says how much moved and this says what, and a proof that can only answer
    /// "1462 pixels" sends whoever reads it back to the code to find out whether the anchor
    /// slipped by one or the window drew a different band entirely.
    pub(super) first_row: String,
    /// How much history there was at that moment, and how many lines were waiting behind the
    /// view. Together with `viewport_top` and `first_row` these are the four numbers that say
    /// whether the anchor held, and the run prints all of them.
    pub(super) scrollback: usize,
    pub(super) unseen: usize,
    /// Where the view was the last time this step looked at it, so a move can be **named**
    /// rather than only found in the difference between two readbacks.
    ///
    /// It was added with the settle, because a failure this step can hit is "the view
    /// moved between the two readings" and the two readings only show the **endpoints** of
    /// that move. `68` is not a whole number of wheel notches (`terminal.wheel_lines` is 3), so
    /// the two lines `viewport 6 -> 68` cannot say **what** moved it, and a number nobody can
    /// attribute is a number the next reader has to re-derive.
    pub(super) last_view: usize,
}

/// How much scrollback the first phase insists on before it believes a wheel had anything to
/// scroll.
///
/// Three clicks of `terminal.wheel_lines` (3) is eighteen lines, so anything below ten would let
/// the proof run against a history that a different `terminal.wheel_lines` cannot reach.
pub(super) const SCROLL_PROOF_MIN_HISTORY: usize = 12;

/// How many lines must arrive **while the view is scrolled back** before the second readback.
///
/// Below this the proof would be satisfied by the echo of the command itself, which is two
/// lines long and proves nothing about 50 lines of output moving a reader.
pub(super) const SCROLL_PROOF_MIN_UNSEEN: usize = 20;

/// How long a `--*-verify` proof's window has to be **unchanged** before the proof reads the
/// surface back. **A second**, and it is milliseconds rather than frames for a measured reason.
///
/// ## What this replaced, and the two failures it had
///
/// `ci/mouse-demo.sh` failed four runs out of four with two numbers that were both true at once
/// — `readback A: viewport 6 lines back` (the six notches were 18) and then `readback B:
/// viewport 6 -> 68`: the last four notches arrived **after** the first readback, so a correct
/// window was reported as one that let the reader's text move.
///
/// The first attempt at a fix counted **frames**, and it failed the same way. The measurement
/// is in the log the run prints, both sides on one wall clock:
///
/// ```text
/// SENT click at 1792352301488465940
/// --scroll-verify: the view is now 6 lines back at 1792352300889   <- first readback taken
/// --scroll-verify: a wheel event of Lines(1.0) arrived at 1792352301499
/// ```
///
/// 610 ms apart, and the proof had already decided the gesture was over inside that window.
///
/// ## Why **frames are not a clock** in this loop
///
/// [`Settle::observe`] runs once per `about_to_wait`, and winit calls that once per
/// **event-loop turn** — not once per drawn frame. A turn happens for every event that
/// arrives, and `ControlFlow::WaitUntil` only *sleeps* when there is nothing to process, so
/// the turn rate is `max(60/s, the event rate)` and unbounded above. Sixty turns therefore
/// says nothing about sixty frames' worth of time: it can be 60 turns in one millisecond.
///
/// Counting **drawn** frames is not the fix either, and for a second reason: with the shell
/// idle, nothing asks for a redraw, so drawn frames arrive only at the caret's blink edges
/// and sixty of them would take half a minute. A proof that waits half a minute is a proof
/// that times out.
///
/// So the clock is the clock. The condition is still "the same thing the reader can see, and
/// no input in between" — it is just measured in milliseconds, which is the one unit that
/// means the same thing to this window, to `xdotool` and to the shell.
///
/// The example overrides it with `--settle-ms N` (`ci/mouse-demo.sh` passes one), so a
/// slower display server can be given more without editing the source.
pub const PROOF_SETTLE_MS: u64 = 1000;

/// "Has this window stopped moving?", and for how long.
///
/// ## Why a type and not a field
///
/// Because it is a rule with a **history**, and the history is the whole point: the rule is
/// "nothing has changed since `changed_at`", which cannot be a comparison against one field.
/// Two proofs reading one rule is the alternative, and they would drift apart.
#[derive(Debug, Clone, Copy, Default)]
pub struct Settle {
    pub(super) last: Option<u64>,
    pub(super) changed_at: Option<std::time::Instant>,
    pub(super) quiet_ms: u64,
}
impl Settle {
    /// One observation. Whether the window has now been unchanged for `quiet_ms`.
    ///
    /// `now` is an argument rather than [`std::time::Instant::now`] inside so the rule is
    /// testable without sleeping, which is the same reason every other decision function in
    /// this crate takes its inputs.
    ///
    /// ## The three ways this says "no"
    ///
    /// * **a different fingerprint** — the reader is looking at something else;
    /// * **input in flight** — somebody has asked for something and no frame has shown it, so
    ///   the window is busy however still it looks;
    /// * **the first observation**, which has nothing to compare against and therefore no
    ///   `changed_at`. That last one matters: a settle that started satisfied would let a
    ///   proof read the surface back before anything had happened at all.
    pub fn observe(
        &mut self,
        fingerprint: u64,
        input_pending: bool,
        now: std::time::Instant,
        quiet_ms: u64,
    ) -> bool {
        if self.last != Some(fingerprint) || input_pending {
            self.last = Some(fingerprint);
            self.changed_at = Some(now);
            self.quiet_ms = 0;
            return false;
        }
        if let Some(at) = self.changed_at {
            self.quiet_ms =
                u64::try_from(now.saturating_duration_since(at).as_millis()).unwrap_or(u64::MAX);
        }
        self.quiet_ms >= quiet_ms
    }

    /// How long the window has been unchanged, in milliseconds.
    pub fn quiet_ms(&self) -> u64 {
        self.quiet_ms
    }

    /// Forgets everything, so the next observation starts again.
    ///
    /// For the moment a proof **changes** the window: after a resize the text on the screen
    /// may be byte-for-byte what it was, and a carried-over clock would settle on the next
    /// observation — which is the transition being measured rather than the state.
    pub fn forget(&mut self) {
        self.last = None;
        self.changed_at = None;
        self.quiet_ms = 0;
    }
}

/// What the grid held at a reading, so an ink count can be printed with its subject.
///
/// Six fields and not a tuple: the callers print three of them in one line and compare two
/// of them, and a tuple makes "which of these is the fingerprint" a question only the call
/// site can answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridSubject {
    pub first: String,
    pub last: String,
    /// How many rows have text on them. The two rows above are the **edges**, and an edge
    /// pair says nothing about what is between them.
    pub rows_with_text: usize,
    /// [`grid_fingerprint`]: changes when — and only when — what the reader can see changes.
    pub fingerprint: u64,
}
impl GridSubject {
    /// Nothing on the screen, and no question about it.
    pub(super) const EMPTY: GridSubject = GridSubject {
        first: String::new(),
        last: String::new(),
        rows_with_text: 0,
        fingerprint: 0,
    };

    /// One line, as `--zoom-verify` prints it.
    // developer's own: command line output
    pub fn line(&self) -> String {
        format!(
            "{} row(s) with text, first `{}`, last `{}`, fingerprint {}",
            self.rows_with_text, self.first, self.last, self.fingerprint
        )
    }

    /// Whether two readings are of **the same text**, which is what makes their ink counts
    /// comparable.
    ///
    /// **Not** `PartialEq`, on purpose: the fingerprint covers the whole grid *through the
    /// viewport*, so it is **expected** to change across a zoom — the grid is 44×21 before and
    /// 40×19 after, which is the very thing the proof is about. Comparing whole subjects would
    /// make every run print "different screens" and the warning would mean nothing.
    pub fn same_text(&self, other: &GridSubject) -> bool {
        self.first == other.first
            && self.last == other.last
            && self.rows_with_text == other.rows_with_text
    }
}

/// Unix milliseconds, for the lines a proof prints when something went wrong.
///
/// ## Why this and not the process's own clock
///
/// Because the question the log has to answer is **"was that event late?"** — and the
/// thing that might be late is a *different process*. `ci/mouse-demo.sh` sends a wheel notch
/// with `xdotool` and both have to be on one timeline, so both print this. A duration since
/// `main()` is not comparable with a shell's `date`, and a proof whose whole point is a
/// race cannot report its own timings in a frame nobody else can read.
pub fn wall_clock_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// The size the renderer draws a cell at, in the atlas's own unit — **quarter pixels**.
///
/// `GlyphKey::size` is `(px * 4.0).round()`, and the verdict compares the cache's stored key
/// against this, so the rounding has to be the renderer's rounding and not a second one. A
/// helper rather than the expression at the call site because there are two of them and a
/// number written twice is a number that will be written differently once.
pub fn quarter_pixels(px: f32) -> u16 {
    (px.max(0.0) * 4.0).round() as u16
}

/// A number that changes when — and only when — **what the reader can see** has changed.
///
/// ## Why a hash and not the snapshot
///
/// `Snapshot` derives `PartialEq`, so "the same" is expressible directly — but building one
/// copies every cell of the grid, and this runs **every frame** of every proof. Folding the
/// rows the viewport is showing is `rows` small allocations and no cell copies, and it is
/// strictly *stronger* than comparing the offset: a wheel that moved the view changes the
/// text of every row, so this answers "the reader is looking at the same thing" rather than
/// "the offset is the same number".
///
/// FNV-1a, and the constants are the published ones — they are the *algorithm's* identity,
/// not a tunable.
pub fn grid_fingerprint(grid: &emuterra_termcore::Grid, viewport_top: usize) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    fn fold(mut h: u64, bytes: &[u8]) -> u64 {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(PRIME);
        }
        // A separator that cannot appear inside the text, so row 1 ending in `ab` and row 2
        // starting in `c` cannot hash the same as one row of `abc`.
        h ^ 0xff
    }
    let mut h = fold(OFFSET, viewport_top.to_string().as_bytes());
    for row in 0..grid.rows() {
        h = fold(h, grid.viewport_row_text(row).as_bytes()).wrapping_mul(PRIME);
    }
    h
}
impl TerminalApp {
    /// The face the chrome's labels are measured with, for the panel's own geometry.
    ///
    /// **Built here and not stored**, because `Measurer` is a font plus a size and the
    /// face is already in `self.faces`: a field would be a second copy of a reference to
    /// something the window owns, and the painter builds the same value on every frame.
    pub(super) fn measurer(&self) -> chrome::Measurer<'_> {
        chrome::Measurer::new(&self.faces.ui, self.chrome.font_px)
    }

    /// Draw a few frames, read the surface back, print the proof and exit.
    ///
    /// This is the application-level answer to `hello --verify`, and it is a much
    /// stronger claim: `hello` proves the **renderer** draws a string, while this
    /// proves that a shell was started, that its output was parsed into a grid,
    /// and that the grid reached the screen. All three, in one number.
    ///
    /// A shell needs a moment to answer, so this waits `frames` frames rather than
    /// one — a proof taken before the first prompt exists would read "nothing was
    /// drawn", which is a true statement about the wrong moment.
    pub fn proving(mut self, frames: u32) -> Self {
        self.verify_frames = Some(frames);
        self.verify_frames_was = frames;
        self
    }

    /// Draws `frames` frames and then writes the surface to `path` as a PPM.
    ///
    /// The gallery capture's own door (`--shot`), and it exists because a wgpu
    /// surface on Linux is in no `xwd` of the root window: the picture has to come
    /// out of the window's own readback ([`crate::window::Window::read_draws`]).
    /// The **same** `GridDraw` list the live frame draws goes to the readback, so
    /// a picture of the tile view is a picture of the tiles and not of one grid
    /// with a tile chrome around it.
    ///
    /// The shot waits for a pending `--demo-state` to have been applied, with a
    /// bound of its own: a picture of the wrong state is worse than no picture,
    /// and a run that waits for ever is worse than both.
    pub fn shooting(mut self, path: impl Into<std::path::PathBuf>, frames: u32) -> Self {
        self.shot = Some(Shot {
            path: path.into(),
            frames,
        });
        self
    }

    /// Answers the **presented-capture handshake** in `dir`, on every frame that
    /// carries a request its answer file does not yet name (see [`crate::capture`]).
    ///
    /// Unlike [`Self::shooting`] this neither counts frames nor exits: the run is
    /// over when the driver says it is, because the driver is the one holding the
    /// second camera — the desktop's own — and it has to be able to point it at the
    /// window **while the window is still photographing itself**.
    ///
    /// A directory that does not exist is refused on the first frame rather than
    /// answered into a path the driver will not read: the handshake's whole claim is
    /// that the two pictures are of the same frame, and a picture written somewhere
    /// else quietly breaks it.
    pub fn capturing_readback(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.readback_capture = Some(dir.into());
        self
    }

    /// Watches the **display-scale capture** directory (see
    /// [`crate::capture_dpi`]): the window is told that its monitor changed, and
    /// it posts the `WM_DPICHANGED` that Windows would send.
    ///
    /// A capture flag and not a product one: without this door the window
    /// reads no file on a frame and pays nothing.
    pub fn capturing_dpi(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.dpi_capture = Some(crate::capture_dpi::DpiCapture::new(dir));
        self
    }

    /// Whether this window is **being photographed** — a `--shot` pending, or a
    /// `--capture-readback` directory being watched.
    ///
    /// One question because two pieces of the frame answer it the same way, and for
    /// the same reason: the status strip's clock. A capture's time is a constant, so
    /// two pictures of one design differ **only** where the design differs; and the
    /// presented-capture proof needs it more than the gallery does, because its whole
    /// claim is that two pictures taken a few milliseconds apart are of one frame —
    /// a claim the one number on the screen that moves once a second would break on
    /// a second boundary, on a machine nobody was watching.
    pub fn capturing_a_picture(&self) -> bool {
        self.shot.is_some() || self.readback_capture.is_some()
    }

    /// The request this window would answer on its next frame: the directory it was
    /// armed with and the id standing in it, or `None` when nothing was asked.
    ///
    /// The **draw** reads the field and not this method — it holds a mutable borrow
    /// of the window across the readback, and a `&self` call there is a borrow the
    /// compiler is right to refuse — so this is the door a test uses to ask whether
    /// the path on the command line is the path the window took.
    pub fn readback_request(&self) -> Option<(std::path::PathBuf, u64)> {
        let dir = self.readback_capture.as_ref()?;
        crate::capture::pending_readback_request(dir).map(|id| (dir.clone(), id))
    }

    /// Prints the **active pane's grid** when the verify pass ends.
    ///
    /// ## Why
    ///
    /// A picture of a terminal is evidence of the **pixels**. The **text** the
    /// window holds is the claim the picture is a picture *of*, and the only
    /// way to check the two against each other is to have both: the picture
    /// from a capture, and the rows from here. A capture of the syntax
    /// highlighting is a claim about words and their colours, and the words
    /// have to be readable — off the picture — to be checked.
    ///
    /// ## What it prints
    ///
    /// The rows the window holds, one per line, with the **row number** in
    /// front of them: a line of text without its number is a text somebody has
    /// to count. The trailing blanks are trimmed, because the width of the
    /// window is not part of the claim — the **leading** ones are kept, because
    /// where a line starts is.
    pub fn dumping_grid(mut self) -> Self {
        self.dump_grid = true;
        self
    }

    /// The grid the window holds, printed for the person reading the log.
    ///
    /// Called at the end of the verify pass, and **not** anywhere else: a dump
    /// on every frame would be a file written sixty times a second.
    pub(super) fn print_grid(&self) {
        let Some(pane) = self.active_pane_index() else {
            println!("grid: no pane");
            return;
        };
        let grid = self.panes[pane].session.terminal().grid();
        println!("grid: {}x{}", grid.cols(), grid.rows());
        for row in 0..grid.rows() {
            println!("{:>3} | {}", row, grid.row_text(row).trim_end());
        }
    }
}
impl TerminalApp {
    /// The active grid's size, in cells.
    pub(super) fn grid_cells(&self) -> (u16, u16) {
        self.active_pane()
            .map(|p| {
                (
                    p.session.terminal().grid().cols(),
                    p.session.terminal().grid().rows(),
                )
            })
            .unwrap_or((0, 0))
    }
}
impl TerminalApp {
    /// How long a readback waits for the window to stop moving, in milliseconds. Set by
    /// `--settle-ms`, and [`PROOF_SETTLE_MS`] when nothing set it.
    pub fn settling_for(mut self, ms: u64) -> Self {
        self.settle_ms = ms;
        self
    }

    /// Has this window stopped moving? **Records** one observation either way.
    ///
    /// The whole settle question, in one place, and it is called from the loop rather than
    /// from a proof: `Settle`'s history is a property of the *window*, and two proofs asking
    /// it through two copies of the rule is how they end up disagreeing.
    ///
    /// The input half is [`crate::instrument::Metrics::input_pending`] and not a guess: a
    /// window that has been handed a key and has not yet drawn the result is **busy**, and
    /// the scroll proof's own failure was four wheel notches still in flight.
    pub(super) fn settled(&mut self) -> bool {
        let fingerprint = self
            .active_pane()
            .map(|p| grid_fingerprint(p.session.terminal().grid(), self.viewport_top()))
            .unwrap_or(0);
        let settled = self.settle.observe(
            fingerprint,
            self.perf.input_pending(),
            std::time::Instant::now(),
            self.settle_ms,
        );
        if settled {
            self.last_viewport = self.viewport_top();
        }
        settled
    }

    /// How long the window has been unchanged, in milliseconds. Zero while it is moving.
    pub fn settle_quiet_ms(&self) -> u64 {
        self.settle.quiet_ms()
    }

    /// The first and the last row of the grid that has something on it, **and how many rows
    /// that is**, plus the fingerprint of everything the reader can see.
    ///
    /// ## Why the numbers are printed beside an ink count
    ///
    /// `--zoom-verify` reported `grid ink 2340 -> 2498` three times with three different
    /// pairs, and the ink **is** the measurement — a number with no subject cannot be compared
    /// with a number from another run. Two rows of text cost nothing and say what was on the
    /// screen: a prompt that is half a line long and a scrollback of eighty `seq` numbers are
    /// two different measurements, and the reader can see which.
    ///
    /// The **row count and the fingerprint** are there because the two rows were not enough:
    /// five runs of the settled proof gave `2236`, `2237`, `2340`, `2340`, `2341` before the
    /// zoom — a 4.6 % spread with the first and last row **identical** every time. So
    /// something between the edges differs from run to run, and a proof whose two halves are
    /// only sometimes the same screen should be able to say so in one line rather than leaving
    /// the next reader to re-derive it.
    ///
    /// Empty strings when the grid is blank, rather than a row of spaces: "nothing was on
    /// the screen" is the answer that matters and spaces hide it.
    pub fn grid_subject_text(&self) -> GridSubject {
        let Some(pane) = self.active_pane() else {
            return GridSubject::EMPTY;
        };
        let grid = pane.session.terminal().grid();
        let mut subject = GridSubject {
            fingerprint: grid_fingerprint(grid, self.viewport_top()),
            ..GridSubject::EMPTY
        };
        for row in 0..grid.rows() {
            let text = grid.viewport_row_text(row);
            if text.trim().is_empty() {
                continue;
            }
            let text = text.trim_end().to_string();
            if subject.rows_with_text == 0 {
                subject.first = text.clone();
            }
            subject.last = text;
            subject.rows_with_text += 1;
        }
        subject
    }

    /// The first character on screen, in any face, that the atlas **already holds** an entry for.
    ///
    /// ## Why the probe is walked rather than chosen
    ///
    /// Because a hard-coded `'W'` proves nothing about *this* window: the character may be one
    /// the font lacks, or in the bold face when the probe looked in the regular one, or simply not
    /// drawn yet. Walking the rows that have text and asking the cache is the question the proof
    /// actually needs answered — "is there a glyph here whose size we can check?" — and it is the
    /// same question a person would ask of a screenshot.
    ///
    /// `None` is a legitimate answer: a window whose screen is blank has nothing to ask about, and
    /// the caller says so rather than probing a character nobody can see.
    pub fn atlas_probe(&self) -> Option<AtlasProbe> {
        let window = self.window.as_ref()?;
        let grid = self.active_pane()?.session.terminal().grid();
        let faces = window.renderer_opt()?.faces_len();
        for row in 0..grid.rows() {
            let text = grid.viewport_row_text(row);
            if text.trim().is_empty() {
                continue;
            }
            for ch in text.chars().filter(|c| !c.is_whitespace()) {
                for face in 0..faces {
                    let face = emuterra_termgpu::FaceId(face);
                    if window
                        .renderer_opt()
                        .and_then(|r| r.atlas_entry_at(face, ch, self.metrics.glyph_px()))
                        .is_some()
                    {
                        return Some(AtlasProbe { face, ch });
                    }
                }
            }
        }
        None
    }

    /// How many rows a "page" is, from the grid rather than a constant.
    pub(super) fn page_rows(&self) -> usize {
        self.active_pane()
            .map(|p| usize::from(p.session.terminal().grid().rows()).saturating_sub(1))
            .unwrap_or(1)
            .max(1)
    }

    /// The active pane's grid height in rows, or `1` when there is no pane.
    ///
    /// **Not [`Self::page_rows`]**, which is one less: the scrollbar's thumb is sized on
    /// what fits on screen and this is what a row's position on the track is a fraction
    /// of. Off by one in either place and every mark on the track is a row too high.
    pub(super) fn grid_rows(&self) -> usize {
        self.active_pane()
            .map(|p| usize::from(p.session.terminal().grid().rows()))
            .unwrap_or(1)
            .max(1)
    }
}
impl TerminalApp {
    /// Puts the view at the live bottom, as [`chrome::ChromeAction::JumpToBottom`] says.
    ///
    /// One line over [`Self::return_view_home`], and it exists for one reason: that
    /// function is `fn`, so the enum's arm could not call it from a `match` that has
    /// already borrowed what it needs, and the alternative was a second
    /// `scroll_to_bottom` call in each of two places. The **test** calls this one too.
    pub fn run_jump_to_bottom(&mut self) -> bool {
        self.return_view_home()
    }
}
impl TerminalApp {
    /// Opens the context menu and reads the surface back **twice**: once with the menu closed
    /// and once with it open, over the same grid. How many pixels differ is the number.
    ///
    /// ## What this proves that state cannot
    ///
    /// That the menu is **drawn**. Everything else about it — that it opened, that it is in
    /// `self.context`, that the hit map has 18 rows — is state, and a menu can be in all of
    /// that state and paint nothing. `0` differing pixels is that bug, and no assertion about
    /// fields would ever have seen it.
    ///
    /// ## Why the readback is **inside** the window
    ///
    /// Because the alternative does not work here. Measured: an `xwd -root` capture of this
    /// window returned **zero** differing pixels both before and after the menu opened — there
    /// is no compositor on this machine, so the window is not on the root's image. Reading the
    /// swapchain needs no compositor and no screenshot format, and it is the same readback
    /// `ci/gui-demo.sh` already relies on.
    ///
    /// `None` when the surface could not be asked (occluded, zero-sized), which is a
    /// **different** answer from "0 pixels differ" and must not be reported as one.
    pub fn prove_the_menu_draws(&mut self) -> Option<(u64, u64)> {
        let size = self.last_size;
        // A window that has never been sized has no layout, and a chrome for a zero-sized
        // window is a chrome with no pixels — which would answer `0` and be indistinguishable
        // from "the menu drew nothing".
        if size == (0, 0) {
            return None;
        }
        let saved = self.context.clone();
        self.context = None;
        let closed = self.frame_parts(size).chrome;
        // A third of the way in, which is **inside** the terminal area on any window this
        // project has a size for: a menu that opens over the status strip is a menu that
        // covers the thing a person is reading.
        let at = (size.0 as f32 * 0.3, size.1 as f32 * 0.3);
        self.context = Some(chrome::ContextMenuState::at(at));
        let open = self.frame_parts(size).chrome;
        // The state is put back **before** the readback, so the next ordinary frame draws
        // whatever the person actually had open.
        self.context = saved;

        // A `Snapshot` and not the `&Grid`: see [`TerminalApp::prove_the_zoom_draws`], where
        // the reason is written down. This method holds a `&mut self` across the readback and
        // the grid borrow would outlive it.
        let screen = self
            .active_pane()
            .map(|p| p.session.terminal().snapshot())?;
        let window = self.window.as_mut()?;
        window.prove_chrome_delta(&screen, &closed, &open)
    }

    /// Draws `frames` frames, proves a `Ctrl+wheel` zoom reaches the **pixels**, prints the
    /// numbers and exits with the verdict.
    ///
    /// The zoom's application needs a surface, so this is its only proof: every headless test
    /// in this crate can see the *request* and nothing else.
    pub fn proving_zoom(mut self, frames: u32) -> Self {
        self.zoom_proof_frames = Some(frames);
        self
    }

    /// Draws `frames` frames, proves the context menu is **painted**, prints the two numbers
    /// and exits with the verdict.
    ///
    /// The exit code carries the verdict, so a CI job does not have to parse the sentence —
    /// the same rule `--verify` follows, and for the same reason: a check that failed and said
    /// nothing looks like a run that reported nothing and looked green.
    pub fn proving_menu(mut self, frames: u32) -> Self {
        self.menu_proof_frames = Some(frames);
        self
    }

    /// Draws `frames` frames, proves the menu bar's **drop-down** is painted, prints the two
    /// numbers and exits with the verdict.
    ///
    /// The same rule the context menu's proof follows, and for the same reason: a menu can
    /// be open in the state, have its rows in the hit map, and paint nothing.
    pub fn proving_menu_bar(mut self, frames: u32) -> Self {
        self.menu_bar_proof_frames = Some(frames);
        self
    }

    /// Proves that the menu bar's **drop-down** is **painted**, and how many pixels of it
    /// changed.
    ///
    /// ## Why the count is of the drop-down's **own rectangle**
    ///
    /// Because the whole surface cannot answer the question: the clock in the status
    /// strip is a different second by the time the second reading is taken, and the
    /// grid's own ink moves with the shell. The drop-down's rectangle holds **only**
    /// the drop-down, so the number is about the panel and about nothing else — the
    /// same reason [`Window::prove_band_delta`] exists for the chrome's own bands.
    ///
    /// `None` when the surface could not be asked (occluded, zero-sized), which is a
    /// **different** answer from "0 pixels differ" and must not be reported as one.
    // developer's own: proof report
    pub fn prove_the_menu_bar_draws(&mut self) -> Option<(u64, u64)> {
        let size = self.last_size;
        // A window that has never been sized has no layout, and a chrome for a
        // zero-sized window is a chrome with no pixels — which would answer `0` and be
        // indistinguishable from "the menu drew nothing".
        if size == (0, 0) {
            return None;
        }
        let saved = self.menu_bar.take();
        let FrameParts {
            chrome: closed,
            map: closed_map,
            ..
        } = self.frame_parts(size);
        // The **View** menu, under its own label in the menu bar. The label's place is
        // the hit map's own — the same frame's map, so the panel opens where the label
        // is drawn and not where a second copy of the arithmetic says it is. The menu
        // opens **over** the toolbar, which is what every other application does.
        let l = self.layout_for(size);
        let x = chrome::MENU_ITEMS
            .iter()
            .position(|label| *label == "View")
            .and_then(|i| {
                closed_map
                    .menu
                    .iter()
                    .find(|s| s.hit == chrome::Hit::MenuItem(i))
            })
            .map(|s| s.band.x)
            .unwrap_or(l.menu_bar.x);
        let at = (x, l.menu_bar.y + l.menu_bar.h);
        let bindings = self.bindings.clone();
        let state = crate::menu_bar::MenuBarState {
            sidebar_visible: !self.chrome.sidebar_collapsed,
            recording: self.is_recording(),
        };
        let Some(open) = crate::menu_bar::OpenMenu::open("View", at, &bindings, &state) else {
            self.menu_bar = saved;
            return None;
        };
        self.menu_bar = Some(open);
        let FrameParts {
            chrome: with, map, ..
        } = self.frame_parts(size);
        // The state is put back **before** the readback, so the next ordinary frame
        // draws whatever the person actually had open.
        self.menu_bar = saved;

        // The rectangle the drop-down occupies, in **window pixels**, from the hit map
        // the same frame built — so the number is about the panel that was drawn and
        // not about a rectangle worked out a second time.
        let panel = Self::menu_bar_panel_rect(&map)?;
        let screen = self
            .active_pane()
            .map(|p| p.session.terminal().snapshot())?;
        let window = self.window.as_mut()?;
        window.prove_band_delta(&screen, &closed, &with, panel)
    }

    /// Draws `frames` frames, proves the panel's **dim** is painted over the
    /// bands around the panel and that the panel's own band is not dimmed, and
    /// exits with the verdict.
    pub fn proving_panel(mut self, frames: u32) -> Self {
        self.panel_proof_frames = Some(frames);
        self
    }

    /// The acceptance proof of the dim, read off the surface.
    ///
    /// Four numbers: `(sidebar differing, sidebar compared, panel differing,
    /// panel compared)`.
    ///
    /// * **the first pair** is the same sidebar drawn with **no panel** and
    ///   with the panel open: the dim is over it, so the pixels must change;
    /// * **the second pair** is the **panel's own band** drawn with the dim's
    ///   alpha as the theme ships it and with the alpha at **zero**: the panel
    ///   is drawn after the dim and is not dimmed, so the pixels must **not**
    ///   change.
    ///
    /// ## Why the two frames are built from the same state
    ///
    /// Because the only difference between them is the dim: the panel, the
    /// grid, the clock's band and the tree are built by the **same**
    /// `frame_parts`, so a difference in the sidebar is the dim and not a
    /// second change that happened to happen. `prove_band_delta` draws one
    /// snapshot under both chromes, so the shell's output cannot move between
    /// the two readbacks either.
    ///
    /// `None` when the surface could not be asked, which is a different answer
    /// from "nothing changed" and must not be reported as one.
    pub fn prove_the_panel_dims(&mut self) -> Option<(u64, u64, u64, u64)> {
        let size = self.last_size;
        if size == (0, 0) {
            return None;
        }
        // A real panel, built by its own module's constructor, and not a row list
        // invented for a proof.
        let saved_modal = self.modal.take();
        let saved_scroll = self.modal_scroll;
        let panel = crate::keygen_dialog::modal(&self.keygen_defaults);
        let title = panel.title.clone();
        let rows = panel.rows.clone();
        self.modal = Some(panel);
        self.modal_scroll = 0;

        let with_dim = self.frame_parts(size).chrome;
        let l = self.layout_for(size);
        let m = self.measurer();
        let panel_band =
            crate::chrome::modal_geometry(&l, &self.chrome, &m, &title, &rows, 0, None).band;
        let sidebar = l.sidebar;

        // The dim **off**: the theme's alpha at zero. A fully transparent
        // rectangle changes nothing at all — measured by
        // `crates/emuterra-termgpu/tests/chrome_alpha.rs` — so this is the same
        // frame with the veil lifted.
        let saved_scrim = self.chrome.scrim;
        self.chrome.scrim = [0.0, 0.0, 0.0, 0.0];
        let without_dim = self.frame_parts(size).chrome;
        self.chrome.scrim = saved_scrim;

        // And the window **without** the panel, as the person had it.
        self.modal = None;
        let without_panel = self.frame_parts(size).chrome;
        self.modal = saved_modal;
        self.modal_scroll = saved_scroll;

        let band_rect = |b: crate::chrome::Band| {
            (
                b.x.max(0.0).round() as u32,
                b.y.max(0.0).round() as u32,
                b.w.max(0.0).round() as u32,
                b.h.max(0.0).round() as u32,
            )
        };
        let screen = self
            .active_pane()
            .map(|p| p.session.terminal().snapshot())?;
        let window = self.window.as_mut()?;
        let (sidebar_differing, sidebar_compared) =
            window.prove_band_delta(&screen, &without_panel, &with_dim, band_rect(sidebar))?;
        let (panel_differing, panel_compared) =
            window.prove_band_delta(&screen, &with_dim, &without_dim, band_rect(panel_band))?;
        Some((
            sidebar_differing,
            sidebar_compared,
            panel_differing,
            panel_compared,
        ))
    }

    /// Draws `frames` frames waiting for a **drag** to make a selection, then counts
    /// the pixels of `terminal.selection_color` in the terminal band.
    ///
    /// The drag itself comes from the display server (`ci/mouse-demo.sh` sends it
    /// with `xdotool`), because a synthetic selection built from inside the window
    /// would prove only that the painter can draw a rectangle the window itself
    /// invented. The proof waits for the window's **own** selection and for the
    /// window to settle, then renders the same grid and chrome twice — once with
    /// the selection's overrides and once without — and counts the colour in
    /// both. The difference between the two counts is what the selection covered.
    pub fn proving_selection(mut self, frames: u32) -> Self {
        self.selection_proof_frames = Some(frames);
        self
    }

    /// The acceptance proof of the selection's colour, read off the surface.
    ///
    /// `(covered, before, compared)`: the pixels of the terminal band carrying the
    /// selection's colour with the selection drawn, the same count in the same
    /// frame without it, and how many pixels the band holds.
    ///
    /// `None` when there is no selection to prove or the surface cannot be asked —
    /// both are **different** answers from "the colour covered nothing" and must
    /// not be reported as one.
    pub fn prove_the_selection_draws(&mut self) -> Option<(u64, u64, u64)> {
        let size = self.last_size;
        if size == (0, 0) {
            return None;
        }
        let pane = self.selection_pane_index()?;
        let selection = self.selection()?;
        // The overrides are asked of the **same** function the live frame asks, so
        // the proof cannot draw a selection the window does not believe in.
        let highlights = {
            let grid = self.panes.get(pane)?.session.terminal().grid();
            selection_highlights(grid, &selection, self.metrics.selection_color)
        };
        if highlights.is_empty() {
            return None;
        }
        let chrome = self.frame_parts(size).chrome;
        let screen = self
            .active_pane()
            .map(|p| p.session.terminal().snapshot())?;
        let band = self.layout_for(size).terminal;
        let rect = (
            band.x.max(0.0).round() as u32,
            band.y.max(0.0).round() as u32,
            band.w.max(0.0).round() as u32,
            band.h.max(0.0).round() as u32,
        );
        // The colour in the readback's own bytes: the schema stores it linear (the
        // shader's input), and the sRGB surface encodes it back to the hex the
        // person wrote — `emuterra_session::colour`'s own conversion, not a second
        // one written here.
        let c = self.metrics.selection_color;
        let rgb = [
            emuterra_session::colour::linear_to_srgb(c[0]),
            emuterra_session::colour::linear_to_srgb(c[1]),
            emuterra_session::colour::linear_to_srgb(c[2]),
        ];
        let window = self.window.as_mut()?;
        window.count_colour_in_band(&screen, &chrome, &highlights, rgb, rect)
    }
}
impl TerminalApp {
    /// Proves that output does not move a **scrolled-back** view, and exits with the verdict.
    ///
    /// `frames` is the budget of **each** phase, not of the run: the first phase waits for the
    /// shell to fill up and for a wheel to scroll it back, the second for output to arrive
    /// while it is scrolled back. Both run out with a printed refusal and a non-zero exit.
    pub fn proving_scroll(mut self, frames: u32) -> Self {
        self.scroll_proof = Some(ScrollProof::Armed { frames });
        self
    }

    /// One step of [`ScrollProof`], called from `about_to_wait`.
    ///
    /// **Takes the state out** rather than borrowing it, because both phases need `&mut self`
    /// to read the surface, and a `match self.scroll_proof.as_mut()` that then calls a method
    /// on `self` is a borrow the compiler is right to refuse.
    pub(super) fn step_scroll_proof(&mut self) {
        let Some(proof) = self.scroll_proof.take() else {
            return;
        };
        self.scroll_proof = Some(match proof {
            ScrollProof::Armed { frames } => self.arm_scroll_proof(frames),
            ScrollProof::Held(held) => self.step_held_scroll_proof(*held),
        });
    }

    /// Phase one: wait for the history to exist, for a wheel to move the view off the bottom,
    /// and for the window to stop moving — then take the first readback.
    ///
    /// ## Why it waits for the **window** to settle and not for the history
    ///
    /// Because the history is still arriving on purpose: the output that has to hold the view is
    /// produced by a command the script started **before** the wheel, so a phase that waited for
    /// the history to stand still would take its first readback *after* that output had landed and
    /// would then wait for output that has already been printed. What has to settle is the
    /// **gesture**, and only this window can say when it is over.
    ///
    /// ## Why "settled" and not "the offset has not moved"
    ///
    /// That was the condition and it is strictly weaker. Measured: readback A landed at 6 lines
    /// back where the six notches were 18, and readback B then saw the view at 68 — the last four
    /// notches arrived after the reading. The offset had stopped moving *in the frames between the
    /// clicks*, which is exactly when a frame counter is satisfied, and the grid's text changes
    /// with the offset, so [`Settle`] — the fingerprint of what the reader can see, plus "no input
    /// is in flight" — is the question that cannot be answered early.
    ///
    /// The viewport is **printed whenever it moves** as well, which is what lets
    /// `ci/mouse-demo.sh` wait for the window's own report instead of a `sleep`: the script is
    /// looking at the same number this function is.
    // developer's own: proof report
    pub(super) fn arm_scroll_proof(&mut self, frames: u32) -> ScrollProof {
        let frames = frames.saturating_sub(1);
        let history = self.active_scrollback_len();
        let viewport_top = self.viewport_top();
        // One observation per frame, **always** — not only when the other two conditions
        // happen to hold. Short-circuiting this call is what let the settle below answer
        // "yes" on its first ever invocation: the count had never been built, and a count
        // that was never built cannot say the window has been still for a second.
        let settled = self.settled();
        if viewport_top != self.last_viewport {
            self.last_viewport = viewport_top;
            println!(
                "--scroll-verify: the view is now {viewport_top} lines back at {} (unchanged for \
                 {} of {} ms, input pending: {})",
                wall_clock_ms(),
                self.settle_quiet_ms(),
                self.settle_ms,
                self.perf.input_pending()
            );
        }
        if history >= SCROLL_PROOF_MIN_HISTORY && viewport_top > 0 && settled {
            return match self.first_scroll_readback(frames) {
                Some(held) => held,
                None => {
                    self.refuse_scroll_proof(
                        "the surface could not be read, so nothing is proven about scrolling",
                    );
                    unreachable!("refuse_scroll_proof ends the run")
                }
            };
        }
        if frames == 0 {
            self.refuse_scroll_proof(&format!(
                "the shell produced {history} lines of scrollback, the wheel left the view \
                 {} lines back, and it then stood still for {} of the {} frames a readback \
                 waits for — so the proof never started",
                self.viewport_top(),
                self.settle_quiet_ms(),
                self.settle_ms
            ));
        }
        ScrollProof::Armed { frames }
    }

    /// Phase two: wait for output **while the view is scrolled back**, read the surface again
    /// and say how many pixels of the reader's own rows moved.
    // developer's own: proof report
    pub(super) fn step_held_scroll_proof(&mut self, held: HeldReadback) -> ScrollProof {
        let mut held = held;
        let frames = held.frames.saturating_sub(1);
        let unseen = self.unseen_lines();
        // **Where the view is, every time it is not where it was.** The two readbacks only
        // show the endpoints of a move; this shows that it happened, when, and with how much
        // history behind it — which is the difference between "the view was dragged" and "the
        // last wheel notch arrived".
        let now = self.viewport_top();
        if now != held.last_view {
            held.last_view = now;
            println!(
                "--scroll-verify: the view moved to {now} lines back at {}, while the first \
                 readback was held, with {} lines of history",
                wall_clock_ms(),
                self.active_scrollback_len()
            );
        }
        if unseen < SCROLL_PROOF_MIN_UNSEEN {
            if frames == 0 {
                self.refuse_scroll_proof(&format!(
                    "only {unseen} lines arrived while the view was scrolled back, so there was \
                     no output for the view to hold still for"
                ));
            }
            return ScrollProof::Held(Box::new(HeldReadback {
                frames,
                before: held.before,
                chrome: held.chrome,
                rect: held.rect,
                rows: held.rows,
                viewport_top: held.viewport_top,
                first_row: held.first_row,
                scrollback: held.scrollback,
                unseen: held.unseen,
                last_view: held.last_view,
            }));
        }
        let Some(after) = self.active_pane().map(|p| p.session.terminal().snapshot()) else {
            self.refuse_scroll_proof(
                "the window has no session, so there is nothing to prove about scrolling",
            );
            unreachable!("refuse_scroll_proof ends the run")
        };
        let Some((differing, compared)) = self
            .window
            .as_mut()
            .and_then(|w| w.prove_grid_delta(&held.before, &after, &held.chrome, held.rect))
        else {
            self.refuse_scroll_proof(
                "the surface could not be read back a second time, so nothing is proven about \
                 scrolling",
            );
            unreachable!("refuse_scroll_proof ends the run")
        };
        println!(
            "the view was {} lines back, {} of the grid's {} rows, and {unseen} lines arrived \
             while it stayed there",
            held.viewport_top,
            held.rows,
            self.applied_active().1
        );
        println!(
            "the scrolled-back view moved {differing} of {compared} pixels under {unseen} lines \
             of output"
        );
        let now_top = self.viewport_top();
        let now_row = self
            .active_pane()
            .map(|p| p.session.terminal().viewport_row_text(0))
            .unwrap_or_default();
        println!(
            "readback B: viewport {} -> {now_top}, history {} -> {}, unseen {} -> {unseen}, row 0 \
             `{}` -> `{}`",
            held.viewport_top,
            held.scrollback,
            self.active_scrollback_len(),
            held.unseen,
            held.first_row.trim_end(),
            now_row.trim_end()
        );
        // The same rule the other proofs follow: the sentence carries the verdict and the exit
        // code carries it for the script. A band of **zero compared** pixels counts as a
        // failure, not a pass — nothing was read, and "nothing moved" is not a thing that can be
        // said about a rectangle that was never measured.
        let held_the_view = differing == 0 && compared > 0;
        println!(
            "the scrolled-back view {}",
            if held_the_view {
                "held"
            } else {
                "DID NOT HOLD"
            }
        );
        std::process::exit(if held_the_view { 0 } else { 1 });
    }

    /// The first readback of the scroll proof: the grid as it is, the chrome it was drawn with,
    /// and the rectangle that comes from the scrollback rather than from the live screen.
    pub(super) fn first_scroll_readback(&mut self, frames: u32) -> Option<ScrollProof> {
        let size = self.last_size;
        if size == (0, 0) {
            return None;
        }
        let before = self.active_pane()?.session.terminal().snapshot();
        let chrome = self.frame_parts(size).chrome;
        let viewport_top = self.viewport_top();
        let first_row = self
            .active_pane()
            .map(|p| p.session.terminal().viewport_row_text(0))
            .unwrap_or_default();
        let scrollback = self.active_scrollback_len();
        let unseen = self.unseen_lines();
        println!(
            "--scroll-verify: readback A: viewport {viewport_top} lines back, {scrollback} lines \
             of history, {unseen} unseen, row 0 is `{}`",
            first_row.trim_end()
        );
        let chrome_frame = chrome::layout(size, &self.chrome);
        // **Only the rows the scrollback is showing.** A viewport `k` lines deep fills its
        // first `k` rows from the history and the rest from the live screen, and the live
        // screen is *supposed* to change when a command runs.
        let rows = viewport_top.min(usize::from(self.applied_active().1));
        if rows == 0 {
            return None;
        }
        let t = &chrome_frame.terminal;
        let held_px = (rows as f32 * self.metrics.cell_height).ceil().max(1.0);
        let rect = (
            t.x.max(0.0) as u32,
            t.y.max(0.0) as u32,
            t.w.max(0.0) as u32,
            held_px.min(t.h.max(0.0)) as u32,
        );
        Some(ScrollProof::Held(Box::new(HeldReadback {
            frames,
            before,
            chrome,
            rect,
            rows,
            viewport_top,
            first_row,
            scrollback,
            unseen,
            last_view: viewport_top,
        })))
    }

    /// Ends a `--scroll-verify` run that never got to its claim.
    ///
    /// A refusal, not a timeout: the sentence says what was missing, because "the proof did
    /// not run" and "the proof failed" are different answers and a script that cannot tell
    /// them apart reports the wrong one. It **never returns**, which is what the two
    /// `unreachable!` arms above say.
    // developer's own: proof report
    pub(super) fn refuse_scroll_proof(&mut self, why: &str) {
        println!("the scroll proof never ran: {why}");
        self.scroll_proof = None;
        std::process::exit(1);
    }

    /// Writes the the design report to `path` when the window's loop ends.
    ///
    /// The other half of [`crate::instrument::Report`]: the numbers exist and are on the
    /// overlay, and this is what lets something that is not a person read them. Without it
    /// every GUI row of `docs/budgets.md` stays `NOT MEASURED` forever, which is what
    /// happened for the whole of M1.
    pub fn with_metrics_report(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.metrics_report = Some(path.into());
        self
    }
}
impl TerminalApp {
    /// Writes the report, if one was asked for, and says why it could not.
    ///
    /// Called from the one place the loop ends. **An error here does not change the exit
    /// code**: a window that worked and a measurements file that failed is a CI problem,
    /// not a broken window, and turning a good run red over a log path would teach people
    /// to ignore the failure.
    pub fn write_metrics_report(&self) {
        let Some(path) = self.metrics_report.as_ref() else {
            return;
        };
        let report = crate::instrument::Report::of(
            &self.perf,
            self.first_frame_at,
            self.last_render_error.as_deref(),
        )
        // The cell size travels with the numbers, so a measurement taken with the sidebar
        // at 320 px is not mistaken for one taken with it at 640 px — and so
        // `ci/mouse-demo.sh` can read the grid's width to check the splitter's drag.
        .with_grid(self.applied_active().0, self.applied_active().1)
        .with_scrollback(
            self.active_scrollback_bytes() as u64,
            self.active_scrollback_len() as u64,
        )
        // `gui_bookmark_click_lan`: the "prompt visible" moments of every
        // session this window opened (`crate::prompt_watch`).
        .with_prompt_events(self.prompt_events.clone())
        .with_pane_scrollback(
            self.panes
                .iter()
                .map(|p| {
                    (
                        p.tab.title.clone(),
                        p.session.terminal().scrollback_len() as u64,
                        p.session.terminal().scrollback().memory_bytes() as u64,
                    )
                })
                .collect(),
        );
        // The window is the only thing that knows which path drew it.
        let report = match self.window.as_ref().and_then(|w| w.atlas_dim()) {
            Some(dim) => report.with_atlas(dim, 1),
            None => report,
        };
        if let Err(e) = report.write(path) {
            eprintln!(
                "the frame report could not be written to {}: {e}",
                path.display()
            );
        }
    }
}
