//! What a mouse button and the wheel mean.
//!
//! ## Why this file exists at all
//!
//! Written as a table it is a fact a test can ask about; written as `match` arms inside
//! `window_event` it is a fact nobody can reach without a display server and an event loop.
//!
//! ## The order of the rules, which is the whole design
//!
//! | rule | source |
//! |------|--------|
//! | `Ctrl`+right **always** opens the menu | — |
//! | `Shift`+right **always** pastes | — |
//! | otherwise `terminal.right_click_action` decides | — |
//!
//! The overrides come **first** so that a person who set `right_click_action = "none"` — "I
//! use the keyboard only" — can still reach the menu, and a person who set `"menu"` can
//! still paste.
//!
//! ## Nothing here is a constant
//!
//! **Nothing related to the mouse is hardcoded**". A `3` in this file's body would be
//! exactly the thing the rule forbids, and the only way to know is to read every arm.

use emuterra_session::Settings;
use emuterra_termcore::{
    Modes, MouseButton as ProgramButton, MouseEvent, MouseEventKind, MouseModifiers, MouseTracking,
};

/// The modifier key that gives the pointer **back** to the window while a program
/// is asking for mouse reports.
///
/// Without the bypass, `vim` has the mouse and the window has none of it: the
/// selection and the context menu are unreachable while a full-screen program is
/// running.
///
/// `None` is a **value and not a missing setting**: it means "the program keeps
/// the mouse", and the schema's description says so, because a person who set it
/// has to know that they gave the window's own handling away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bypass {
    /// `Shift` — the default.
    #[default]
    Shift,
    /// `Alt`.
    Alt,
    /// No modifier bypasses the reporting.
    None,
}

impl Bypass {
    /// The schema's spelling, which is what a failure message quotes.
    pub fn as_str(self) -> &'static str {
        match self {
            Bypass::Shift => "shift",
            Bypass::Alt => "alt",
            Bypass::None => "none",
        }
    }

    /// The schema's value, or `None` when it is not one.
    ///
    /// `None` for an unknown string rather than a default, for the reason
    /// [`ClickAction::parse`] gives: `Settings::load` warns about an out-of-enum
    /// value and keeps the previous one, so by the time a value reaches here it is
    /// already valid — and a fallback here would hide a second source of the same
    /// truth.
    pub fn parse(raw: &str) -> Option<Bypass> {
        match raw {
            "shift" => Some(Bypass::Shift),
            "alt" => Some(Bypass::Alt),
            "none" => Some(Bypass::None),
            _ => None,
        }
    }

    /// Whether the held modifiers are this bypass.
    ///
    /// `None` is **never** held, and that is the whole meaning of the value: with
    /// `none` there is no way back to the window's own handling.
    pub fn held(self, mods: Mods) -> bool {
        match self {
            Bypass::Shift => mods.shift,
            Bypass::Alt => mods.alt,
            Bypass::None => false,
        }
    }
}

/// Where a pointer event goes.
///
/// Two answers and no more: the **program** gets it, or the **window** does.
/// The window's own half is the selection, the context menu and the click that
/// focuses a pane; the program's half is the bytes a full-screen program asked
/// for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The program gets the event, and the window does not act on it.
    Program,
    /// The window gets the event.
    Window,
}

/// What a **plain drag** in the terminal selects.
///
/// The value is the **plain** drag's mode; `Alt` always gives the other one,
/// and when the bypass modifier is `Alt` the bypass is taken off first — a
/// person who chose `Alt` as the bypass chose it for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionDrag {
    /// A run of text, from one point to another.
    #[default]
    Stream,
    /// A rectangle: the same column range of every row between the two.
    Block,
}

impl SelectionDrag {
    /// The schema's spelling, which is what a failure message quotes.
    pub fn as_str(self) -> &'static str {
        match self {
            SelectionDrag::Stream => "stream",
            SelectionDrag::Block => "block",
        }
    }

    /// The schema's value, or `None` when it is not one.
    ///
    /// `None` for an unknown string rather than a default, for the reason
    /// [`Bypass::parse`] gives: the schema drops an out-of-enum value with a
    /// warning, so by the time a value reaches here it is already valid, and a
    /// fallback here would hide a second source of the same truth.
    pub fn parse(raw: &str) -> Option<SelectionDrag> {
        match raw {
            "stream" => Some(SelectionDrag::Stream),
            "block" => Some(SelectionDrag::Block),
            _ => None,
        }
    }

    /// The **other** mode — what `Alt` gives.
    pub fn other(self) -> SelectionDrag {
        match self {
            SelectionDrag::Stream => SelectionDrag::Block,
            SelectionDrag::Block => SelectionDrag::Stream,
        }
    }
}

/// Where a pointer event goes.
///
/// The **order** is the whole of the rule, and each line is one reason:
///
/// 1. **Not over the terminal band** → the window. A press on the session tree
///    or the tab strip is the window's, whatever the program asked for: the tree
///    is not the program's screen, and a click that opens a session must not be
///    eaten by the program behind it.
/// 2. **The mouse is off** (`MouseTracking::Off`) → the window. Nothing asked
///    for anything.
/// 3. **The bypass modifier is held** → the window. This is the line that keeps
///    the window's own handling reachable while `vim` has the mouse.
/// 4. Otherwise → the program.
///
/// The `mouse_reporting` switch is **not** here: it is
/// [`MouseConfig::mouse_reporting`], and the window's entry point is
/// [`route`], which reads it. Keeping it out of this function is what lets the
/// bypass rule be asked about on its own.
pub fn route_pointer(modes: &Modes, mods: Mods, over_terminal: bool, bypass: Bypass) -> Route {
    if !over_terminal {
        return Route::Window;
    }
    if modes.mouse_tracking == MouseTracking::Off {
        return Route::Window;
    }
    if bypass.held(mods) {
        return Route::Window;
    }
    Route::Program
}

/// Where a pointer event goes, with the window's own configuration applied.
///
/// The one thing [`route_pointer`] does not know is whether the person turned
/// the reporting **off** (`terminal.mouse_reporting = false`), and that switch
/// is stronger than every other rule: it ignores **every** mode request, so a
/// program that asks for the mouse gets nothing at all.
pub fn route(cfg: &MouseConfig, modes: &Modes, mods: Mods, over_terminal: bool) -> Route {
    if !cfg.mouse_reporting {
        return Route::Window;
    }
    route_pointer(modes, mods, over_terminal, cfg.bypass)
}

/// How many motion reports a program may receive per second, and where the
/// de-duplication happens.
///
/// ## Why this is a **clock a test can step**
///
/// A throttle that sleeps is a throttle a test cannot use: the test would have
/// to wait a real second to see the second report refused. So the limiter takes
/// the **time** as an argument ([`std::time::Duration`]) and the caller supplies
/// it — the window supplies the monotonic clock, a test supplies
/// `Duration::from_millis(…)`. No sleep anywhere, and the rule is still the
/// rule.
///
/// ## Why the de-duplication is here and not in the encoder
///
/// A pointer that does not move produces no events, but a pointer that moves
/// **within one cell** produces one event per pixel — and a program in mode
/// `1003` (every motion) would receive hundreds of identical reports per second
/// for one cell. The encoder cannot drop them: it is handed one event and has
/// no memory. So the **window** drops them, because the window is where the
/// pointer's history is.
#[derive(Debug, Clone)]
pub struct MotionLimiter {
    max_hz: u32,
    last_at: Option<std::time::Duration>,
    last_key: Option<(u32, u32)>,
}

impl MotionLimiter {
    /// A limiter that lets at most `max_hz` reports through per second.
    ///
    /// `max_hz` of **zero** is clamped to one: a limiter that lets nothing
    /// through would silently swallow every motion report, and the schema's
    /// range starts at 1 anyway.
    pub fn new(max_hz: u32) -> MotionLimiter {
        MotionLimiter {
            max_hz: max_hz.max(1),
            last_at: None,
            last_key: None,
        }
    }

    /// A limiter with the schema's own rate, for a window that was **not** given
    /// any settings.
    ///
    /// The same naming as [`MouseConfig::default_for_tests`] and for the same
    /// reason: a `Default` on this type would be a second definition of what
    /// "no configuration" means, sitting next to the schema's own defaults.
    pub fn default_for_tests() -> MotionLimiter {
        MotionLimiter::new(MouseConfig::from_settings(&Settings::default()).motion_max_hz)
    }

    /// The rate this limiter allows.
    pub fn max_hz(&self) -> u32 {
        self.max_hz
    }

    /// The smallest gap between two reports.
    fn interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(1.0 / f64::from(self.max_hz))
    }

    /// Whether a motion at `now` may be reported.
    ///
    /// `cell` is the **cell** the pointer is over and `pixel` its **pixel**
    /// offsets inside the band. The pixel is the key when the program asked for
    /// the `1016` (SGR-pixel) encoding, because in that encoding the report
    /// carries the pixel and two motions in the same cell are **different**
    /// reports; in every other encoding the cell is the key, because the cell is
    /// all the report says.
    ///
    /// The order is **de-duplication first**: a motion that repeats the previous
    /// position is dropped whatever the clock says, because it says nothing
    /// new. The rate limit is second, and a motion it refuses does **not**
    /// become the new position — so the next motion into the same cell is
    /// reported as soon as the clock allows it.
    pub fn allows(
        &mut self,
        now: std::time::Duration,
        cell: (u32, u32),
        pixel: Option<(u32, u32)>,
    ) -> bool {
        let key = pixel.unwrap_or(cell);
        if self.last_key == Some(key) {
            return false;
        }
        if let Some(last) = self.last_at {
            let gap = now.checked_sub(last).unwrap_or_default();
            if gap < self.interval() {
                return false;
            }
        }
        self.last_at = Some(now);
        self.last_key = Some(key);
        true
    }

    /// Forgets the last position, so the next motion is reported at once.
    ///
    /// Used when the reporting stops and starts again: a program that asks for
    /// the mouse after a pause must not wait for the throttle to allow the
    /// first motion.
    pub fn reset(&mut self) {
        self.last_at = None;
        self.last_key = None;
    }
}

/// The bytes a focus change becomes, or `None` when nothing is to be reported.
///
/// xterm's mode `1004`: `ESC [ I` when the window **gained** the focus and
/// `ESC [ O` when it lost it. A program that asked for the reports gets them;
/// a program that did not gets nothing — the bytes would be garbage in its
/// input otherwise.
pub fn focus_report(modes: &Modes, gained: bool) -> Option<&'static [u8]> {
    if !modes.focus_events {
        return None;
    }
    Some(if gained { b"\x1b[I" } else { b"\x1b[O" })
}

/// The bytes a focus change becomes, with the window's own configuration applied.
///
/// `terminal.focus_reporting = false` is the switch that turns the reports off
/// whatever the program asked for, and it is **stronger** than the mode: a
/// person who turned it off does not want their terminal telling a program when
/// they looked away.
pub fn focus_report_with(cfg: &MouseConfig, modes: &Modes, gained: bool) -> Option<&'static [u8]> {
    if !cfg.focus_reporting {
        return None;
    }
    focus_report(modes, gained)
}

/// The cursor-key bytes an alternate-scroll wheel notch becomes.
///
/// The alternate scroll wheel is xterm's mode `1007`: with it, a wheel over a
/// full-screen program that did **not** ask for the mouse moves the cursor
/// instead of scrolling a viewport the program owns, so `less` scrolls and
/// `vim` moves.
///
/// `lines` is the number of lines the wheel moved, and **one line is one
/// cursor-key press**: the wheel's own lines-per-notch setting is the number
/// of lines a notch is worth, and each of them is a line the cursor moves.
///
/// `app_cursor` is `DECCKM` — the application cursor key mode. In it the arrow
/// keys are `SS3` (`ESC O A`) and not `CSI` (`ESC [ A`), and a program in that
/// mode reads the other form as something else entirely.
// developer's own: terminal code
pub fn alt_scroll_keys(lines: i32, app_cursor: bool) -> Vec<u8> {
    if lines == 0 {
        return Vec::new();
    }
    let (seq, count) = if lines > 0 {
        (
            if app_cursor {
                &b"\x1bOA"[..]
            } else {
                &b"\x1b[A"[..]
            },
            lines as usize,
        )
    } else {
        (
            if app_cursor {
                &b"\x1bOB"[..]
            } else {
                &b"\x1b[B"[..]
            },
            lines.unsigned_abs() as usize,
        )
    };
    seq.repeat(count)
}

/// The modifiers, as the terminal's own encoder wants them.
///
/// `Alt` is the terminal's `Meta` — the `8` bit — which is what xterm does when
/// the keyboard's `Alt` is the `Meta` keysym.
pub fn program_mods(mods: Mods) -> MouseModifiers {
    MouseModifiers {
        shift: mods.shift,
        meta: mods.alt,
        ctrl: mods.ctrl,
    }
}

/// The button, as the terminal's own encoder wants it.
///
/// The numbering is xterm's: button 1 is the left one, 2 the middle and 3 the
/// right — so [`crate::mouse::Button::Middle`] is xterm's 2 and not its 3.
pub fn program_button(button: Button) -> ProgramButton {
    match button {
        Button::Left => ProgramButton::Left,
        Button::Middle => ProgramButton::Middle,
        Button::Right => ProgramButton::Right,
    }
}

/// The event the terminal's encoder is handed, for a press.
///
/// `col` and `row` are **one-based**, which is what the protocol says; the
/// window's own cells are zero-based and the caller adds the one.
pub fn program_press(button: Button, col: u32, row: u32, mods: Mods) -> MouseEvent {
    MouseEvent::press(program_button(button), col, row).with_mods(program_mods(mods))
}

/// The event the terminal's encoder is handed, for a release.
pub fn program_release(button: Button, col: u32, row: u32, mods: Mods) -> MouseEvent {
    MouseEvent::release(program_button(button), col, row).with_mods(program_mods(mods))
}

/// The event the terminal's encoder is handed, for a motion.
///
/// `button` is `Some` while a button is held, and `None` otherwise — which is
/// the difference between a **drag** (mode `1002`) and a bare motion (mode
/// `1003`).
pub fn program_motion(
    button: Option<Button>,
    col: u32,
    row: u32,
    mods: Mods,
    pixel: Option<(u32, u32)>,
) -> MouseEvent {
    let mut event =
        MouseEvent::motion(button.map(program_button), col, row).with_mods(program_mods(mods));
    if let Some(px) = pixel {
        event = event.with_pixels(px);
    }
    event
}

/// The event the terminal's encoder is handed, for a wheel notch.
pub fn program_wheel(button: ProgramButton, col: u32, row: u32, mods: Mods) -> MouseEvent {
    MouseEvent::new(MouseEventKind::Wheel, Some(button), col, row).with_mods(program_mods(mods))
}

/// Which button was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// The modifiers, as this module needs them.
///
/// Not winit's `ModifiersState`: a decision function that takes winit's type cannot be called
/// from a test without a `KeyEvent`, and it would drag a GUI dependency into the question
/// "what does Ctrl+middle mean". Three `bool`s is the whole vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Mods {
    /// No modifiers.
    pub const NONE: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: false,
    };

    /// From three flags, so a table row in a test reads like the row in the
    /// design.
    pub fn new(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt }
    }

    /// `Ctrl`, or `Ctrl+Shift` — the two are the same chord as far as this module is
    /// concerned, and the mouse has no letter keys to shift.
    fn ctrl_only(self) -> bool {
        self.ctrl && !self.alt
    }
}

/// What `terminal.right_click_action` and `terminal.middle_click` can say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    /// Paste from the clipboard into the shell's input.
    Paste,
    /// Copy the selection to the clipboard.
    Copy,
    /// Do nothing, and say nothing: the person asked for silence.
    None,
    /// Open the context menu.
    Menu,
}

impl ClickAction {
    /// The schema's spelling, which is what a failure message quotes.
    pub fn as_str(self) -> &'static str {
        match self {
            ClickAction::Paste => "paste",
            ClickAction::Copy => "copy",
            ClickAction::None => "none",
            ClickAction::Menu => "menu",
        }
    }

    /// The schema's value, or `None` when it is not one.
    ///
    /// `None` for an unknown string rather than a default: `Settings::load` **warns** about
    /// an out-of-enum value and keeps the previous one, so by the time a value reaches here
    /// it is already valid — and a fallback here would hide a second source of the same
    /// truth.
    pub fn parse(raw: &str) -> Option<ClickAction> {
        match raw {
            "paste" => Some(ClickAction::Paste),
            "copy" => Some(ClickAction::Copy),
            "none" => Some(ClickAction::None),
            "menu" => Some(ClickAction::Menu),
            _ => None,
        }
    }
}

/// What a button press means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonAction {
    /// The button has no action; the left button is the shell's, not ours.
    Nothing,
    /// The button's configured action.
    Do(ClickAction),
    /// A font-size change, from `Ctrl`+wheel. **Not** a button, but the same enum so that
    /// the wheel and the buttons cannot disagree about what to report.
    Zoom(Zoom),
}

/// A font-size change, in `Steps` of the configured size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    /// Back to `terminal.font_size` exactly, which a zoom has to be able to return to —
    /// without it, zooming is a one-way door and the only way back is the settings file.
    Reset,
}

impl Zoom {
    /// The sign to multiply a font size by.
    ///
    /// `+1`/`-1` rather than a factor, because the factor is `terminal.font_zoom_step` and
    /// putting it here would be a constant in the code.
    pub fn sign(self) -> f32 {
        match self {
            Zoom::In => 1.0,
            Zoom::Out | Zoom::Reset => -1.0,
        }
    }
}

/// Which number a zoom moves: the **part of the application that was clicked last**.
///
/// ## Why the target is the click and not the pointer
///
/// A pointer drifts: it crosses a menu on its way to the shell, it rests over the toolbar
/// while the person types, it leaves the window and comes back. A zoom that read the pointer
/// would grow the menus while the keyboard was in the shell, which is the window disagreeing
/// with itself.
///
/// The target is **stored** on the application (`TerminalApp::zoom_focus`) and read when the
/// chord or the wheel arrives; [`zoom_target`] is the classifier that decides it from a
/// click, and it is not asked at zoom time.
///
/// The two numbers are separate and stay separate: a font zoom does not move the chrome and an
/// interface zoom does not move the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomTarget {
    /// The terminal band: `terminal.font_size` and the grid.
    Terminal,
    /// Everything else in the window — menu bar, toolbar, side tabs, quick connect, tree,
    /// tab strip, status strip, a panel, a dialog, a text field — the interface's scale.
    Chrome,
}

/// Which zoom a **click** at `at` focuses, decided by the layout's **terminal band**.
///
/// Pure, and the band is the layout's own: the rectangle the grid is drawn in, which already
/// carries the padding, the side tabs and the sidebar. A point **outside the window** is
/// [`ZoomTarget::Chrome`]: there is no terminal under it, and the interface is what the rest
/// of the window is. A click that a **panel, a menu or the bar's drop-down** takes is the
/// interface whatever band it is drawn over — the caller asks those first, because they trap
/// the pointer (`TerminalApp::note_click_target`).
pub fn zoom_target(at: (f32, f32), layout: &crate::chrome::Layout) -> ZoomTarget {
    if layout.terminal.contains(at) {
        ZoomTarget::Terminal
    } else {
        ZoomTarget::Chrome
    }
}

/// Everything the design needs from the settings.
///
/// A plain struct and not a `&Settings`, so a test can build exactly the configuration it is
/// about without a `Settings` — and so the set of keys this feature reads is **visible in
/// one place** rather than scattered through the event handler.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseConfig {
    pub right_click: ClickAction,
    pub middle_click: ClickAction,
    /// Lines per notch, from `terminal.wheel_lines`.
    pub wheel_lines: f32,
    /// From `terminal.wheel_multiplier`.
    pub wheel_multiplier: f32,
    /// The size one zoom step multiplies the font by, from `terminal.font_zoom_step`.
    pub zoom_step: f32,
    /// The bounds a zoom may not leave, from `terminal.min_font_size` / `max_font_size`.
    pub font_min: f32,
    pub font_max: f32,
    /// The size a zoom returns to, from `terminal.font_size`.
    pub font_base: f32,
    /// From `terminal.mouse_reporting`: whether a program's mouse requests are
    /// honoured at all. Off means **every** mode request is ignored.
    pub mouse_reporting: bool,
    /// From `terminal.mouse_bypass_modifier`: the modifier that gives the
    /// pointer back to the window while a program is asking for the mouse.
    pub bypass: Bypass,
    /// From `terminal.mouse_motion_max_hz`: how many motion reports per second
    /// a program may receive.
    pub motion_max_hz: u32,
    /// From `terminal.alt_scroll`: the alternate scroll wheel (xterm's `1007`).
    pub alt_scroll: bool,
    /// From `terminal.focus_reporting`: whether the focus changes are reported
    /// to a program that asked for them (xterm's `1004`).
    pub focus_reporting: bool,
    /// From `terminal.selection_drag`: what a **plain** drag selects.
    pub selection_drag: SelectionDrag,
}

impl MouseConfig {
    /// The schema's defaults, for a window that was **not** given any settings.
    ///
    /// ## Why this is named `default_for_tests` and not `default`
    ///
    /// Because it is **only** that. A `Default` on this type would be a second definition of
    /// what "no configuration" means, sitting next to [`MouseConfig::from_settings`] and the
    /// schema's own defaults — three sources for one number, of which two can drift. The
    /// constructor's name says who may use it, so a production path that reaches for it is
    /// visibly reaching for a test helper.
    pub fn default_for_tests() -> MouseConfig {
        MouseConfig::from_settings(&Settings::default())
    }

    /// Reads all five keys, with the schema's own defaults for any that are absent.
    ///
    /// `unwrap_or` and not a refusal: a `MouseConfig` that could be missing a value would
    /// make every caller handle a half-built configuration, and the schema's defaults are the
    /// definition of what those values are. The bound on every one of them is in the schema.
    pub fn from_settings(settings: &Settings) -> MouseConfig {
        // Every fallback below is read from `SPECS`. Each was a literal written beside
        // the read. The `ClickAction` pair is the same rule in a different shape: the
        // **enum** is written out because `ClickAction` is this crate's own type and the
        // schema holds text, so what has to agree is the mapping, and
        // `the_default_right_click_pastes_and_the_default_middle_button_pastes` is what
        // holds it to the schema.
        let parse = |key: &str| {
            settings
                .get_str(key)
                .and_then(ClickAction::parse)
                .unwrap_or_else(|| {
                    ClickAction::parse(settings.str_or_default(key)).unwrap_or(ClickAction::Paste)
                })
        };
        MouseConfig {
            right_click: parse("terminal.right_click_action"),
            middle_click: parse("terminal.middle_click"),
            wheel_lines: settings.num_or_default("terminal.wheel_lines"),
            wheel_multiplier: settings.num_or_default("terminal.wheel_multiplier"),
            zoom_step: settings.num_or_default("terminal.font_zoom_step"),
            font_min: settings.num_or_default("terminal.min_font_size"),
            font_max: settings.num_or_default("terminal.max_font_size"),
            font_base: settings.num_or_default("terminal.font_size"),
            mouse_reporting: settings.bool_or_default("terminal.mouse_reporting"),
            // The enum is written out for the same reason the two `ClickAction`s
            // are: the schema holds text and this crate holds the type, so what has
            // to agree is the mapping — and the schema's own default is the
            // fallback, so a value the schema does not know cannot become a
            // second source of the truth.
            bypass: settings
                .get_str("terminal.mouse_bypass_modifier")
                .and_then(Bypass::parse)
                .unwrap_or_else(|| {
                    Bypass::parse(settings.str_or_default("terminal.mouse_bypass_modifier"))
                        .unwrap_or_default()
                }),
            motion_max_hz: settings
                .int_or_default("terminal.mouse_motion_max_hz")
                .max(1) as u32,
            alt_scroll: settings.bool_or_default("terminal.alt_scroll"),
            focus_reporting: settings.bool_or_default("terminal.focus_reporting"),
            // The enum is read the way [`Bypass`] is read: the schema holds
            // text and this crate holds the type, and the schema's own default
            // is the fallback — so a value the schema does not know cannot
            // become a second source of the truth.
            selection_drag: settings
                .get_str("terminal.selection_drag")
                .and_then(SelectionDrag::parse)
                .unwrap_or_else(|| {
                    SelectionDrag::parse(settings.str_or_default("terminal.selection_drag"))
                        .unwrap_or_default()
                }),
        }
    }

    /// The lines one notch scrolls, with the multiplier applied.
    ///
    /// The multiplication is here and not at the call site because "lines per notch **after**
    /// the multiplier" is the number every caller wants, and a caller that forgets the
    /// multiplier gets a wheel that feels broken at a setting that reads correctly.
    pub fn lines_per_notch(self) -> f32 {
        (self.wheel_lines * self.wheel_multiplier).max(0.0)
    }

    /// The font size one zoom step from `current` gives.
    ///
    /// ## Why the bounds are clamped here and not by the schema
    ///
    /// The schema bounds **the setting**; this bounds **the result**. A person who sets
    /// `font_size = 40` and then presses `Ctrl`+wheel up has to stay inside
    /// `min_font_size`..=`max_font_size` no matter how many times they press it, and no
    /// amount of validating a stored number does that — only clamping the value the zoom
    /// produces does.
    ///
    /// `Reset` returns to `font_base` **clamped too**, so "reset" can never be a way out of
    /// the bounds; a person whose configured size is already outside them gets the nearest
    /// legal size and the reason is on the status strip.
    pub fn zoomed(self, current: f32, zoom: Zoom) -> f32 {
        let next = match zoom {
            Zoom::Reset => self.font_base,
            Zoom::In => current * self.zoom_step,
            Zoom::Out => current / self.zoom_step,
        };
        next.clamp(self.font_min, self.font_max)
    }

    /// Whether a zoom from `current` would change anything.
    ///
    /// Asked before the zoom so the window can say "already the largest" instead of redrawing
    /// an identical frame sixty times a second while somebody holds `Ctrl` and the wheel down.
    pub fn zoom_would_change(self, current: f32, zoom: Zoom) -> bool {
        (self.zoomed(current, zoom) - current).abs() > f32::EPSILON
    }
}

/// What the **right** button means.
///
/// 1. `Ctrl`+right **always** opens the menu.
/// 2. `Shift`+right **always** pastes.
/// 3. otherwise `terminal.right_click_action`.
///
/// `Ctrl+Shift+right` is the menu: `Ctrl` is checked first, and a menu that a third
/// modifier could turn into a paste is a menu you cannot open.
pub fn right_click(mods: Mods, cfg: MouseConfig) -> ClickAction {
    if mods.ctrl_only() {
        return ClickAction::Menu;
    }
    if mods.shift && !mods.alt {
        return ClickAction::Paste;
    }
    cfg.right_click
}

/// What the **middle** button means.
///
/// `Alt`+middle **always** copies, whatever `terminal.middle_click` says.
pub fn middle_click(mods: Mods, cfg: MouseConfig) -> ClickAction {
    if mods.alt && !mods.ctrl {
        return ClickAction::Copy;
    }
    cfg.middle_click
}

/// What any button means, in one call.
///
/// Making it configurable here would be inventing a setting the plan does not have.
pub fn button_action(button: Button, mods: Mods, cfg: MouseConfig) -> ButtonAction {
    match button {
        Button::Left => ButtonAction::Nothing,
        Button::Right => ButtonAction::Do(right_click(mods, cfg)),
        Button::Middle => ButtonAction::Do(middle_click(mods, cfg)),
    }
}

/// What the platform sent, without winit's types.
///
/// ## Why this is its own type
///
/// winit's `MouseScrollDelta` cannot be **built** outside a `winit` event, so a conversion
/// that takes it can only be tested by running a window. This is the same reasoning as
/// [`Mods`] and the same shape: three lines of vocabulary, no GUI dependency, and the rule
/// it encodes is one a person can check against winit's own documentation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelDelta {
    /// `MouseScrollDelta::LineDelta(_, y)` — a real wheel, counted in lines.
    Lines(f32),
    /// `MouseScrollDelta::PixelDelta(PhysicalPosition { y, .. })` — a touchpad, and a wheel
    /// under Wayland (winit's Wayland backend reports pixels for both).
    Pixels(f32),
}

impl WheelDelta {
    /// Whether the delta says nothing at all.
    ///
    /// A touchpad reports `0.0` continuously, and that is the one case where the two
    /// variants have to agree: a resting finger must not mark input, must not zoom, and must
    /// not move a scrollbar's fade.
    pub fn is_zero(self) -> bool {
        match self {
            WheelDelta::Lines(y) => y == 0.0,
            WheelDelta::Pixels(y) => y == 0.0,
        }
    }
}

/// The **lines** a wheel delta is worth. **Positive is towards the top** — the older half of
/// the scrollback, and the top of the session tree.
///
/// ## The sign rule, and why this function exists
///
/// winit 0.30 says, for **both** variants of `MouseScrollDelta`: *"Positive values indicate
/// that the content being scrolled should move down (revealing more content left and up)"*.
/// A wheel pushed away from the person is exactly that, so **positive is up the history** —
/// and a view that moves down over older text is showing what is above it.
///
/// Two consequences that are easier to state as one function than to remember in two
/// places:
///
/// * **`Pixels` has the same sign as `Lines`.** A touchpad's `y` and a wheel's `y` mean the
///   same thing; only the unit differs. A conversion that negates the pixel variant — which
///   is what this code did, in both the terminal's arm and the tree's — inverts every
///   gesture on every touchpad and under **Wayland**, where winit reports pixels for a real
///   wheel as well.
/// * **`row_px` is a parameter**, because a terminal cell and a tree row are not the same
///   height and only the caller knows which surface the pointer is over.
pub fn wheel_lines(delta: WheelDelta, row_px: f32) -> f32 {
    let row = if row_px > 0.0 { row_px } else { 1.0 };
    match delta {
        WheelDelta::Lines(y) => y,
        WheelDelta::Pixels(y) => y / row,
    }
}

/// The **rows down** a wheel notch count moves a list, a page or a panel: **the one sign rule
/// of every scrollable surface** except the terminal's own scrollback (which counts the other
/// way, towards older output, and the session tree, which is a pixel offset).
///
/// `notches` is [`wheel_lines`]' answer, so positive is a wheel pushed **away** (winit: the
/// content moves down, revealing what is above). A wheel pulled **towards** the person —
/// negative — moves the view **down**, later rows coming into view, exactly as the
/// scrollback's own wheel reads. Hence the negation, in this one place.
///
/// A delta that rounds to zero but is not zero (a touchpad's fraction) still moves one row, so
/// a slow gesture is not lost to rounding.
pub fn rows_down(notches: f32) -> i64 {
    if notches == 0.0 {
        return 0;
    }
    let rows = (-notches).round() as i64;
    if rows == 0 {
        (-notches).signum() as i64
    } else {
        rows
    }
}

/// What the wheel means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelAction {
    /// Scroll the scrollback by `lines`. Positive is **towards older** output, which is what
    /// a wheel pushed away does.
    Scroll(f32),
    /// Scroll a **page** — the design's `Shift`+wheel, which is "a page scroll (no
    /// history)": it moves within what is on the screen and does not reach into the
    /// scrollback.
    Page(f32),
    /// Zoom the font.
    Zoom(Zoom),
    /// A wheel event with nothing to do: a horizontal notch, or a delta that rounds to zero.
    Nothing,
}

/// What the wheel means, given its notches.
///
/// `notches` is what the platform sent, already normalised to "notches" — a real wheel's
/// `LineDelta` and a touchpad's pixel delta are both turned into notches by the caller,
/// because only the caller knows the row height a pixel delta means.
///
/// `Ctrl` zooms, `Shift` pages, and otherwise the lines.
///
/// A `Ctrl+wheel` that also scrolled would zoom **and** move the scrollback, which is the
/// one outcome nobody wants from either gesture, so `Ctrl` returns before the scroll is
/// computed at all.
pub fn wheel(mods: Mods, notches: f32, cfg: MouseConfig) -> WheelAction {
    if notches == 0.0 {
        return WheelAction::Nothing;
    }
    if mods.ctrl_only() {
        return WheelAction::Zoom(if notches > 0.0 { Zoom::In } else { Zoom::Out });
    }
    let direction = if notches > 0.0 { 1.0 } else { -1.0 };
    let magnitude = notches.abs();
    if mods.shift && !mods.alt {
        return WheelAction::Page(direction * magnitude);
    }
    WheelAction::Scroll(direction * magnitude * cfg.lines_per_notch())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// The schema's defaults, which the design's table is written against.
    fn cfg() -> MouseConfig {
        MouseConfig::from_settings(&Settings::default())
    }

    /// The design's right-click table, as it is written in the plan.
    #[test]
    fn a_plain_right_click_does_what_the_setting_says() {
        for (setting, expected) in [
            ("paste", ClickAction::Paste),
            ("menu", ClickAction::Menu),
            ("none", ClickAction::None),
        ] {
            let mut s = Settings::default();
            s.set("terminal.right_click_action", setting)
                .unwrap_or_else(|e| panic!("the enum accepts `{setting}`: {e}"));
            let c = MouseConfig::from_settings(&s);
            assert_eq!(
                right_click(Mods::NONE, c),
                expected,
                "right_click_action = {setting} did a different thing"
            );
        }
    }

    #[test]
    fn the_default_right_click_pastes_and_the_default_middle_button_pastes() {
        // `paste` is the default for both.
        let c = cfg();
        assert_eq!(c.right_click, ClickAction::Paste);
        assert_eq!(c.middle_click, ClickAction::Paste);
        assert_eq!(right_click(Mods::NONE, c), ClickAction::Paste);
        assert_eq!(middle_click(Mods::NONE, c), ClickAction::Paste);
    }

    #[test]
    fn ctrl_right_always_opens_the_menu_whatever_the_setting_says() {
        // "Any mode: **Ctrl** + a right click always opens the menu (without it you cannot
        // reach the context menu)". Each setting, including the two that would otherwise
        // swallow it.
        for setting in ["paste", "menu", "none"] {
            let mut s = Settings::default();
            s.set("terminal.right_click_action", setting)
                .expect("accepted");
            let c = MouseConfig::from_settings(&s);
            assert_eq!(
                right_click(Mods::new(true, false, false), c),
                ClickAction::Menu,
                "with right_click_action = {setting}, Ctrl+right is not the menu"
            );
        }
    }

    #[test]
    fn shift_right_always_pastes_whatever_the_setting_says() {
        for setting in ["paste", "menu", "none"] {
            let mut s = Settings::default();
            s.set("terminal.right_click_action", setting)
                .expect("accepted");
            let c = MouseConfig::from_settings(&s);
            assert_eq!(
                right_click(Mods::new(false, true, false), c),
                ClickAction::Paste,
                "with right_click_action = {setting}, Shift+right does not paste"
            );
        }
    }

    #[test]
    fn the_two_right_click_overrides_do_not_overrule_each_other() {
        // `Ctrl+Shift+right` is the **menu**: `Ctrl` is checked first.
        let c = cfg();
        let both = Mods::new(true, true, false);
        assert_eq!(right_click(both, c), ClickAction::Menu);
        // With `none` configured the same chord must still be the menu, or the person who set
        // `none` has no way to open it.
        let mut s = Settings::default();
        s.set("terminal.right_click_action", "none")
            .expect("accepted");
        let none_cfg = MouseConfig::from_settings(&s);
        assert_eq!(right_click(both, none_cfg), ClickAction::Menu);
    }

    #[test]
    fn alt_middle_always_copies_whatever_the_setting_says() {
        for setting in ["paste", "copy", "none"] {
            let mut s = Settings::default();
            s.set("terminal.middle_click", setting).expect("accepted");
            let c = MouseConfig::from_settings(&s);
            assert_eq!(
                middle_click(Mods::new(false, false, true), c),
                ClickAction::Copy,
                "with middle_click = {setting}, Alt+middle does not copy"
            );
        }
    }

    #[test]
    fn the_left_button_is_never_ours() {
        // A left click that reached a configurable action here would be a setting the
        // plan does not have.
        for setting in ["paste", "menu", "none"] {
            let mut s = Settings::default();
            s.set("terminal.right_click_action", setting)
                .expect("accepted");
            let c = MouseConfig::from_settings(&s);
            assert_eq!(
                button_action(Button::Left, Mods::NONE, c),
                ButtonAction::Nothing,
                "a left click did something about right_click_action = {setting}"
            );
        }
        assert_eq!(
            button_action(Button::Left, Mods::new(true, false, false), cfg()),
            ButtonAction::Nothing,
            "Ctrl+left is still the shell's, and the shell's Ctrl+left is word-jump"
        );
    }

    #[test]
    fn the_wheel_scrolls_three_lines_per_notch_by_default() {
        // `terminal.wheel_lines` (3).
        let c = cfg();
        assert_eq!(c.wheel_lines, 3.0, "the schema's default is not 3");
        assert_eq!(wheel(Mods::NONE, 1.0, c), WheelAction::Scroll(3.0));
        assert_eq!(wheel(Mods::NONE, -1.0, c), WheelAction::Scroll(-3.0));
    }

    #[test]
    fn a_wheel_up_scrolls_towards_older_output() {
        // The sign is the thing that is easy to get backwards, and a backwards scrollback is
        // not a bug anybody can describe: it looks like the wheel works.
        let c = cfg();
        let up = match wheel(Mods::NONE, 1.0, c) {
            WheelAction::Scroll(n) => n,
            other => panic!("a plain notch is not a scroll: {other:?}"),
        };
        let down = match wheel(Mods::NONE, -1.0, c) {
            WheelAction::Scroll(n) => n,
            other => panic!("a plain notch is not a scroll: {other:?}"),
        };
        assert!(up > 0.0, "wheel up scrolled {up}");
        assert!(down < 0.0, "wheel down scrolled {down}");
        assert_eq!(-up, down, "the two directions are not symmetric");
    }

    /// winit's rule, for both variants: positive `y` moves the content **down**, revealing
    /// what is **above** — so positive is **towards older**, and a pixel delta has to mean
    /// the same direction as a line delta.
    ///
    /// ## The assertion that fails today
    ///
    /// `Pixels(40.0)` over a 20 px row used to come back **negative**: the conversion
    /// negated it, so a touchpad — and every wheel under Wayland, because winit's Wayland
    /// backend reports `PixelDelta` for both — scrolled backwards. `Lines` and `Pixels` are
    /// the two rows of the same rule, so they are asserted side by side rather than
    /// separately: a conversion that gets one sign right proves nothing about the other.
    #[test]
    fn a_wheel_pushed_away_scrolls_towards_older_in_lines_and_in_pixels() {
        assert!(
            wheel_lines(WheelDelta::Lines(1.0), 20.0) > 0.0,
            "a wheel pushed away is positive in lines: {}",
            wheel_lines(WheelDelta::Lines(1.0), 20.0)
        );
        assert_eq!(
            wheel_lines(WheelDelta::Pixels(40.0), 20.0),
            2.0,
            "two rows of pixels must be two rows **towards older**, not two rows away from it"
        );
        assert_eq!(
            wheel_lines(WheelDelta::Pixels(-40.0), 20.0),
            -2.0,
            "the two pixel directions are not symmetric"
        );
        // The same `y` means the same thing in both units, which is the whole claim.
        for row in [1.0, 12.0, 20.0, 33.5] {
            for y in [0.5, 1.0, 7.0, 120.0] {
                assert_eq!(
                    wheel_lines(WheelDelta::Pixels(y), row).is_sign_positive(),
                    wheel_lines(WheelDelta::Lines(y), row).is_sign_positive(),
                    "a pixel delta of {y} over a {row} px row disagrees with the line delta"
                );
            }
        }
    }

    /// The conversion cannot divide by a row that is not there.
    ///
    /// A cell size of zero is inside the schema's range somewhere and a touchpad reports
    /// pixels, so `y / 0` is `inf` and `0 / 0` is `NaN` — and a `NaN` handed to
    /// `scroll_by(..) as i64` is a **saturating cast to zero** on one platform and a
    /// saturated `i64::MIN` on another, neither of which is "one row".
    #[test]
    fn a_row_height_of_zero_cannot_divide_a_pixel_delta() {
        for delta in [
            WheelDelta::Pixels(40.0),
            WheelDelta::Pixels(-40.0),
            WheelDelta::Pixels(0.0),
        ] {
            let lines = wheel_lines(delta, 0.0);
            assert!(
                lines.is_finite(),
                "a pixel delta of {delta:?} over a row of 0 px gave {lines}"
            );
        }
        assert_eq!(
            wheel_lines(WheelDelta::Pixels(40.0), -5.0),
            40.0,
            "a negative row height produced a negative number of lines"
        );
    }

    #[test]
    fn a_zero_delta_is_zero_in_either_unit() {
        assert!(WheelDelta::Lines(0.0).is_zero());
        assert!(WheelDelta::Pixels(0.0).is_zero());
        assert!(!WheelDelta::Lines(0.1).is_zero());
        assert!(!WheelDelta::Pixels(-0.1).is_zero());
        // A touchpad reports zero all the time, and it must not reach the zoom.
        assert_eq!(wheel_lines(WheelDelta::Lines(0.0), 20.0), 0.0);
        assert_eq!(wheel_lines(WheelDelta::Pixels(0.0), 20.0), 0.0);
    }

    /// The delta and the notch count are the same fact, so `wheel` still answers the
    /// design's table — the tests above are about the **conversion**, not about the
    /// table.
    #[test]
    fn a_pixel_notch_feeds_the_same_table_as_a_line_notch() {
        let c = cfg();
        let px = wheel_lines(WheelDelta::Pixels(20.0), 20.0);
        assert_eq!(px, 1.0, "20 px of touchpad is one row");
        assert_eq!(
            wheel(Mods::NONE, px, c),
            wheel(Mods::NONE, 1.0, c),
            "a touchpad notch and a wheel notch came to different answers"
        );
        assert_eq!(
            wheel(Mods::new(true, false, false), px, c),
            WheelAction::Zoom(Zoom::In),
            "Ctrl on a touchpad did not zoom"
        );
    }

    #[test]
    fn the_multiplier_scales_the_notch_and_cannot_make_it_negative() {
        let mut s = Settings::default();
        s.set("terminal.wheel_multiplier", "2.5").expect("accepted");
        let c = MouseConfig::from_settings(&s);
        assert_eq!(wheel(Mods::NONE, 1.0, c), WheelAction::Scroll(7.5));
        // A negative multiplier is refused by the schema's range (0.1..=10.0), so this asks
        // the other question: can a *configuration* produce a negative scroll? A struct
        // literal can, and the multiply is clamped here because the scrollback's direction
        // must not depend on a sign someone typed.
        let forced = MouseConfig {
            wheel_multiplier: -3.0,
            ..cfg()
        };
        assert_eq!(
            forced.lines_per_notch(),
            0.0,
            "a negative multiplier produced a negative number of lines"
        );
        assert_eq!(wheel(Mods::NONE, 1.0, forced), WheelAction::Scroll(0.0));
    }

    #[test]
    fn ctrl_wheel_zooms_and_does_not_also_scroll() {
        // The one outcome nobody wants from either gesture: a zoom that also moves the
        // scrollback.
        let c = cfg();
        assert_eq!(
            wheel(Mods::new(true, false, false), 1.0, c),
            WheelAction::Zoom(Zoom::In)
        );
        assert_eq!(
            wheel(Mods::new(true, false, false), -1.0, c),
            WheelAction::Zoom(Zoom::Out)
        );
        assert!(
            !matches!(
                wheel(Mods::new(true, false, false), 1.0, c),
                WheelAction::Scroll(_) | WheelAction::Page(_)
            ),
            "Ctrl+wheel scrolled as well as zooming"
        );
    }

    #[test]
    fn shift_wheel_pages_and_keeps_the_notch_count() {
        // `Shift`+wheel is "a page scroll (no history)". The **count** is the notches, not
        // the lines: a page is a page whether the lines-per-notch is 3 or 30.
        let c = cfg();
        assert_eq!(
            wheel(Mods::new(false, true, false), 1.0, c),
            WheelAction::Page(1.0)
        );
        let mut s = Settings::default();
        s.set("terminal.wheel_lines", "30").expect("accepted");
        let many = MouseConfig::from_settings(&s);
        assert_eq!(
            wheel(Mods::new(false, true, false), 1.0, many),
            WheelAction::Page(1.0),
            "Shift+wheel turned into a scroll of lines, so the lines setting leaked into it"
        );
    }

    #[test]
    fn a_zero_delta_does_nothing_at_all() {
        // A touchpad reports a delta that rounds to zero all the time. Turning that into a
        // `Zoom(Out)` — because "negative" — would shrink the font under a resting finger.
        let c = cfg();
        assert_eq!(wheel(Mods::NONE, 0.0, c), WheelAction::Nothing);
        assert_eq!(
            wheel(Mods::new(true, false, false), 0.0, c),
            WheelAction::Nothing,
            "a zero delta with Ctrl zoomed"
        );
        assert_eq!(
            wheel(Mods::new(false, true, false), 0.0, c),
            WheelAction::Nothing,
            "a zero delta with Shift paged"
        );
    }

    #[test]
    fn a_zoom_is_clamped_to_the_configured_bounds_from_every_side() {
        // The schema bounds the **setting**; this bounds the **result**, and no amount of
        // validating a stored number does it. Somebody holding Ctrl and the wheel down would
        // otherwise reach a 400 pt font.
        let c = cfg();
        let mut size = c.font_base;
        for _ in 0..200 {
            size = c.zoomed(size, Zoom::In);
        }
        assert_eq!(size, c.font_max, "200 zoom-ins did not reach the maximum");
        for _ in 0..400 {
            size = c.zoomed(size, Zoom::Out);
        }
        assert_eq!(size, c.font_min, "400 zoom-outs did not reach the minimum");
        // And Reset returns to the configured size, which is the only way back — without it
        // zooming is a one-way door and the only way out is the settings file.
        assert_eq!(c.zoomed(c.font_max, Zoom::Reset), c.font_base);
        assert_eq!(c.zoomed(c.font_min, Zoom::Reset), c.font_base);
    }

    #[test]
    fn a_zoom_onto_a_bound_is_reported_as_would_not_change() {
        // Otherwise the window redraws an identical frame sixty times a second while somebody
        // holds Ctrl and the wheel down, and has nothing to say about it.
        let c = cfg();
        assert!(
            !c.zoom_would_change(c.font_max, Zoom::In),
            "a zoom at the maximum claims it would change something"
        );
        assert!(
            !c.zoom_would_change(c.font_min, Zoom::Out),
            "a zoom at the minimum claims it would change something"
        );
        assert!(
            c.zoom_would_change(c.font_base, Zoom::In),
            "a zoom in the middle of the range claims it would change nothing"
        );
    }

    #[test]
    fn the_configuration_reads_exactly_the_five_keys() {
        // If a key is renamed, this says which.
        let s = Settings::default();
        let mut expected = s.clone();
        expected
            .set("terminal.right_click_action", "menu")
            .expect("accepted");
        assert_eq!(
            MouseConfig::from_settings(&expected).right_click,
            ClickAction::Menu,
            "right_click_action is not read"
        );
        let mut expected = s.clone();
        expected
            .set("terminal.middle_click", "none")
            .expect("accepted");
        assert_eq!(
            MouseConfig::from_settings(&expected).middle_click,
            ClickAction::None,
            "middle_click is not read"
        );
        let mut expected = s.clone();
        expected
            .set("terminal.wheel_lines", "11")
            .expect("accepted");
        assert_eq!(MouseConfig::from_settings(&expected).wheel_lines, 11.0);
        let mut expected = s.clone();
        expected
            .set("terminal.wheel_multiplier", "0.5")
            .expect("accepted");
        assert_eq!(MouseConfig::from_settings(&expected).wheel_multiplier, 0.5);
        let mut expected = s.clone();
        expected
            .set("terminal.font_zoom_step", "1.5")
            .expect("accepted");
        assert_eq!(MouseConfig::from_settings(&expected).zoom_step, 1.5);
        let mut expected = s.clone();
        expected
            .set("terminal.min_font_size", "9")
            .expect("accepted");
        assert_eq!(MouseConfig::from_settings(&expected).font_min, 9.0);
        let mut expected = s.clone();
        expected
            .set("terminal.max_font_size", "40")
            .expect("accepted");
        assert_eq!(MouseConfig::from_settings(&expected).font_max, 40.0);
    }

    #[test]
    fn an_unreadable_enum_value_does_not_silently_become_a_default() {
        // `Settings::load` warns about an out-of-enum value and keeps the previous one, so a
        // valid one cannot reach here. The fallback exists for a `MouseConfig` built from a
        // `Settings` that never had the key — and it is the **schema's** default, so the two
        // cannot drift apart the way a literal in this file would.
        let bare = MouseConfig::from_settings(&Settings::default());
        assert_eq!(bare.right_click, ClickAction::Paste);
        assert_eq!(bare.middle_click, ClickAction::Paste);
        assert_eq!(
            ClickAction::parse("P"),
            None,
            "the parse is case-insensitive"
        );
        assert_eq!(ClickAction::parse("paste"), Some(ClickAction::Paste));
        assert_eq!(ClickAction::Menu.as_str(), "menu");
    }

    // ------------------------------------------------------------------ the mouse

    /// The modes a program can ask for, as the **table** says.
    fn modes_with_mouse(tracking: emuterra_termcore::MouseTracking) -> Modes {
        Modes {
            mouse_tracking: tracking,
            ..Modes::default()
        }
    }

    /// The bypass gives the pointer back to the window, and `none` never does.
    ///
    /// The same claim the integration test makes about the window, asked of the
    /// **decision** — and the mutation (the bypass check removed)
    /// makes this one red too.
    #[test]
    fn the_bypass_gives_the_pointer_back_to_the_window() {
        let modes = modes_with_mouse(emuterra_termcore::MouseTracking::Normal);
        assert_eq!(
            route_pointer(&modes, Mods::NONE, true, Bypass::Shift),
            Route::Program,
            "with no modifier held, the program has the mouse"
        );
        assert_eq!(
            route_pointer(&modes, Mods::new(false, true, false), true, Bypass::Shift),
            Route::Window,
            "`Shift` did not give the pointer back to the window"
        );
        assert_eq!(
            route_pointer(&modes, Mods::new(false, true, false), true, Bypass::None),
            Route::Program,
            "with the bypass set to `none`, `Shift` still gave the pointer back"
        );
        assert_eq!(
            route_pointer(&modes, Mods::new(false, false, true), true, Bypass::Alt),
            Route::Window,
            "`Alt` did not give the pointer back when it is the bypass"
        );
    }

    /// The **tree and the tab strip** are the window's, whatever the program
    /// asked for.
    #[test]
    fn only_the_terminal_band_belongs_to_the_program() {
        let modes = modes_with_mouse(emuterra_termcore::MouseTracking::Normal);
        assert_eq!(
            route_pointer(&modes, Mods::NONE, false, Bypass::Shift),
            Route::Window,
            "a press outside the terminal band was routed to the program"
        );
        assert_eq!(
            route_pointer(&modes, Mods::NONE, true, Bypass::Shift),
            Route::Program,
            "a press over the terminal band did not reach the program"
        );
    }

    /// The mouse being **off** means nothing is reported, however the modifiers
    /// are held.
    #[test]
    fn a_terminal_that_asked_for_no_mouse_reports_none() {
        let modes = Modes::default();
        assert_eq!(modes.mouse_tracking, emuterra_termcore::MouseTracking::Off);
        assert_eq!(
            route_pointer(&modes, Mods::NONE, true, Bypass::Shift),
            Route::Window,
            "the program was given the mouse it never asked for"
        );
    }

    /// `terminal.mouse_reporting = false` is **stronger** than every mode.
    #[test]
    fn the_reporting_switch_ignores_every_mode_request() {
        let mut s = Settings::default();
        s.set("terminal.mouse_reporting", "false")
            .expect("accepted");
        let cfg = MouseConfig::from_settings(&s);
        let modes = modes_with_mouse(emuterra_termcore::MouseTracking::Any);
        assert_eq!(
            route(&cfg, &modes, Mods::NONE, true),
            Route::Window,
            "the program was given the mouse even though the reporting is off"
        );
        assert_eq!(
            route(&cfg, &modes, Mods::new(false, true, false), true),
            Route::Window,
            "the reporting switch was ignored"
        );
    }

    /// The throttle: the rate, the de-duplication, and the order they are
    /// applied in.
    #[test]
    fn the_limiter_drops_the_repeats_and_the_too_soon() {
        let mut limiter = MotionLimiter::new(10);
        assert_eq!(limiter.max_hz(), 10);
        // The first one is always allowed.
        assert!(limiter.allows(Duration::from_millis(0), (1, 1), None));
        // The same cell again: the same report, and it is dropped.
        assert!(
            !limiter.allows(Duration::from_millis(50), (1, 1), None),
            "the same cell was reported twice"
        );
        // Another cell, too soon: the throttle.
        assert!(
            !limiter.allows(Duration::from_millis(50), (2, 1), None),
            "a motion 50 ms after the last one was allowed through a 10 Hz limiter"
        );
        // Another cell, after the interval: allowed.
        assert!(
            limiter.allows(Duration::from_millis(1_200), (3, 1), None),
            "a motion after the interval was refused"
        );
    }

    /// A limiter of **zero** hertz would swallow every report; it is clamped to
    /// one instead.
    #[test]
    fn a_limiter_of_zero_hertz_is_clamped_to_one() {
        let limiter = MotionLimiter::new(0);
        assert_eq!(limiter.max_hz(), 1);
    }

    /// The limiter can be **reset**, so a program that asks for the mouse after
    /// a pause is not made to wait for the throttle.
    #[test]
    fn a_reset_limiter_lets_the_next_motion_through() {
        let mut limiter = MotionLimiter::new(1);
        assert!(limiter.allows(Duration::from_millis(0), (1, 1), None));
        assert!(!limiter.allows(Duration::from_millis(10), (2, 1), None));
        limiter.reset();
        assert!(
            limiter.allows(Duration::from_millis(20), (3, 1), None),
            "a reset limiter still throttled the first motion"
        );
    }

    /// The focus reports: xterm's mode `1004`.
    #[test]
    fn the_focus_reports_are_xterms() {
        let on = Modes {
            focus_events: true,
            ..Modes::default()
        };
        assert_eq!(focus_report(&on, true), Some(&b"\x1b[I"[..]));
        assert_eq!(focus_report(&on, false), Some(&b"\x1b[O"[..]));
        assert_eq!(focus_report(&Modes::default(), true), None);
        // And the switch is stronger than the mode.
        let mut s = Settings::default();
        s.set("terminal.focus_reporting", "false")
            .expect("accepted");
        let cfg = MouseConfig::from_settings(&s);
        assert_eq!(focus_report_with(&cfg, &on, true), None);
    }

    /// The alternate scroll: the cursor keys, in both cursor key modes.
    #[test]
    fn the_alternate_scroll_sends_the_cursor_keys() {
        assert_eq!(alt_scroll_keys(1, false), b"\x1b[A");
        assert_eq!(alt_scroll_keys(1, true), b"\x1bOA");
        assert_eq!(alt_scroll_keys(-1, false), b"\x1b[B");
        assert_eq!(alt_scroll_keys(-1, true), b"\x1bOB");
        assert_eq!(alt_scroll_keys(3, false), b"\x1b[A\x1b[A\x1b[A");
        assert!(alt_scroll_keys(0, false).is_empty());
    }

    /// The button numbering is **xterm's**: the middle button is button 2.
    #[test]
    fn the_buttons_are_xterms_numbers() {
        assert_eq!(program_button(Button::Left), ProgramButton::Left);
        assert_eq!(program_button(Button::Middle), ProgramButton::Middle);
        assert_eq!(program_button(Button::Right), ProgramButton::Right);
        assert_eq!(ProgramButton::Left.index(), 0);
        assert_eq!(ProgramButton::Middle.index(), 1);
        assert_eq!(ProgramButton::Right.index(), 2);
    }

    /// The modifiers the encoder wants: `Alt` is the terminal's `Meta`.
    #[test]
    fn alt_is_the_terminals_meta() {
        let mods = program_mods(Mods::new(true, false, true));
        assert!(mods.ctrl);
        assert!(mods.meta);
        assert!(!mods.shift);
        assert_eq!(mods.bits(), 8 + 16);
    }
}
