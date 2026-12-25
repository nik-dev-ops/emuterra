//! ## What this is
//!
//! A **pure function**: [`encode_mouse`] turns one mouse event and the modes
//! in force into the bytes a program receives, or into `None` — "do not
//! report". It lives beside `keys.rs` (the keyboard encoder) because both
//! answer the same question: *what bytes does this input become?* It touches
//! no window, no screen and no session, so every rule in it can be asked about
//! with a byte string and no display server.
//!
//! The alternative — encoding inside the window's event handler — is the defect this crate keeps
//! finding: the arithmetic would live where no test can reach it. The window's job is to decide
//! **whether** an event is a report at all and to hand it here; this file decides **how** it is
//! written.
//!
//! ## The oracle
//!
//! The bytes are **xterm's**, and the sources are named here so a reader can
//! check them:
//!
//! - xterm's `ctlseqs`, the section *Mouse Tracking*
//!   (<https://invisible-island.net/xterm/ctlseqs/ctlseqs.html>), for the
//!   protocol, the encodings and the coordinate ceilings.
//! - xterm's own implementation, `button.c` (`EditorButton`,
//!   `EmitButtonCode`, `EmitMousePosition`, `BtnCode`), for the arithmetic:
//!   the `+32` bias, the modifier bits, the motion bit, the wheel's `+64`,
//!   and the fact that `1005` writes the **same** values as UTF-8.
//!
//! ## The rules, in one place
//!
//! | | |
//! |---|---|
//! | the button code | `32` + the modifier bits + the motion bit + the button's own bits |
//! | the modifiers | `4` shift, `8` meta, `16` control |
//! | the motion bit | `32`, added when the event is a motion |
//! | the button's own bits | the button number `& 3`, plus `64` for the wheel, plus `128` for the buttons 8–11 |
//! | the coordinates | the cell coordinate, **one-based**; `+32` in the X10 family, as a decimal in the SGR and urxvt families |
//!
//! The wheel's buttons are `64`…`67` **in the SGR family** and `96`…`99` in
//! the X10 family, because the X10 family's code carries the `+32` bias and
//! the SGR family's does not. That difference is measured, not remembered: it
//! is in the tests as
//! `the_wheel_button_is_64_in_sgr_and_96_in_the_x10_family`.
//!
//! ## The two places this refuses where xterm would not
//!
//! 1. **A coordinate the encoding cannot hold is not reported.** xterm clamps the coordinate to the
//!    ceiling and writes a `0` byte.
//!    223) is a **refusal to report** past it, never a wrapped byte"* — and a
//!    byte that says "column 0" is a click in the wrong place, which is worse
//!    than no click at all.
//! 2. **The wheel's release is not a report of its own.** xterm's document
//!    says so (*"Release events for the wheel buttons are not reported"*), and
//!    a program that counted the wheel's press and its release would count
//!    every notch twice.
//!
//! Both are decisions and not transcriptions, and both have a test.

use crate::modes::{Modes, MouseEncodingKind, MouseTracking};

/// The largest cell coordinate the X10 encoding can carry.
///
/// The byte written is the coordinate plus 32, and a byte is at most 255, so
/// the coordinate can be at most 223. Past it the event is **not reported**
/// (see the module's header).
pub const X10_MAX_COORDINATE: u32 = 223;

/// The largest cell coordinate the `1005` (UTF-8) encoding can carry.
///
/// The value written is the coordinate plus 32, and UTF-8's two-byte form
/// reaches 2047, so the coordinate can be at most 2015 — the ceiling xterm's
/// `ctlseqs` names.
pub const UTF8_MAX_COORDINATE: u32 = 2015;

/// What happened to the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseEventKind {
    /// A button went down.
    Press,
    /// A button came up.
    Release,
    /// The pointer moved.
    Motion,
    /// The wheel turned.
    Wheel,
}

/// Which button an event is about.
///
/// The names are xterm's: the wheel's four directions are buttons 4 to 7, and
/// [`MouseButton::Other`] carries the numbers 8 to 11 that xterm encodes with
/// the `+128` bit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseButton {
    /// Button 1.
    Left,
    /// Button 2.
    Middle,
    /// Button 3.
    Right,
    /// Button 4 — the wheel up.
    WheelUp,
    /// Button 5 — the wheel down.
    WheelDown,
    /// Button 6 — the wheel left.
    WheelLeft,
    /// Button 7 — the wheel right.
    WheelRight,
    /// A button xterm numbers 8 to 11.
    Other(u8),
}

impl MouseButton {
    /// xterm's button number.
    ///
    /// The wheel's buttons are **4 to 7**, not 3 to 6: xterm leaves the
    /// number 3 for the release, so a button number of 3 would be ambiguous.
    pub fn index(self) -> u8 {
        match self {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            MouseButton::WheelUp => 4,
            MouseButton::WheelDown => 5,
            MouseButton::WheelLeft => 6,
            MouseButton::WheelRight => 7,
            MouseButton::Other(n) => n,
        }
    }

    /// The button's own bits in the button code.
    ///
    /// The low two bits carry the button, `64` carries the wheel's four
    /// buttons and `128` carries the buttons 8 to 11.
    pub fn bits(self) -> u8 {
        let index = self.index();
        let mut bits = index & 3;
        if index & 4 != 0 {
            bits += 64;
        }
        if index & 8 != 0 {
            bits += 128;
        }
        bits
    }

    /// Whether this is one of the wheel's four buttons.
    pub fn is_wheel(self) -> bool {
        matches!(
            self,
            MouseButton::WheelUp
                | MouseButton::WheelDown
                | MouseButton::WheelLeft
                | MouseButton::WheelRight
        )
    }
}

/// The modifier keys held down while the mouse event happened.
///
/// xterm's `Meta` is the `8` bit. A terminal that has no `Meta` key reports
/// `Alt` as `Meta`, which is what xterm does when the keyboard's `Alt` is
/// the `Meta` keysym.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MouseModifiers {
    /// The `Shift` key: the `4` bit.
    pub shift: bool,
    /// The `Meta` (or `Alt`) key: the `8` bit.
    pub meta: bool,
    /// The `Control` key: the `16` bit.
    pub ctrl: bool,
}

impl MouseModifiers {
    /// The modifiers' bits, as they go into the button code.
    pub fn bits(self) -> u8 {
        let mut bits = 0;
        if self.shift {
            bits += 4;
        }
        if self.meta {
            bits += 8;
        }
        if self.ctrl {
            bits += 16;
        }
        bits
    }
}

/// One mouse event, in the terminal's own terms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MouseEvent {
    /// What happened.
    pub kind: MouseEventKind,
    /// Which button, or `None` for a motion with no button held.
    pub button: Option<MouseButton>,
    /// The modifier keys held down.
    pub mods: MouseModifiers,
    /// The cell column, **one-based**.
    pub col: u32,
    /// The cell row, **one-based**.
    pub row: u32,
    /// The pointer's pixel offsets inside the terminal band, **zero-based**.
    ///
    /// Only the `1016` (SGR-pixel) encoding uses them; every other encoding
    /// reports the cell. The protocol's ordinates are one-based, so the
    /// encoder adds one.
    pub px: Option<(u32, u32)>,
}

impl MouseEvent {
    /// An event of any kind.
    pub fn new(kind: MouseEventKind, button: Option<MouseButton>, col: u32, row: u32) -> Self {
        MouseEvent {
            kind,
            button,
            mods: MouseModifiers::default(),
            col,
            row,
            px: None,
        }
    }

    /// A button went down.
    pub fn press(button: MouseButton, col: u32, row: u32) -> Self {
        MouseEvent::new(MouseEventKind::Press, Some(button), col, row)
    }

    /// A button came up.
    pub fn release(button: MouseButton, col: u32, row: u32) -> Self {
        MouseEvent::new(MouseEventKind::Release, Some(button), col, row)
    }

    /// The pointer moved, with or without a button held.
    pub fn motion(button: Option<MouseButton>, col: u32, row: u32) -> Self {
        MouseEvent::new(MouseEventKind::Motion, button, col, row)
    }

    /// The wheel turned.
    pub fn wheel(button: MouseButton, col: u32, row: u32) -> Self {
        MouseEvent::new(MouseEventKind::Wheel, Some(button), col, row)
    }

    /// The same event, with the modifier keys held down.
    pub fn with_mods(mut self, mods: MouseModifiers) -> Self {
        self.mods = mods;
        self
    }

    /// The same event, with the pointer's pixel offsets.
    pub fn with_pixels(mut self, px: (u32, u32)) -> Self {
        self.px = Some(px);
        self
    }
}

/// The bytes a mouse event becomes, or `None` when it is **not reported**.
///
/// `None` means one of these, and each of them is a decision:
///
/// - the mouse is off (`MouseTracking::Off`);
/// - the tracking mode does not ask for this kind of event — mode `9` asks
///   for presses only, mode `1000` for presses and releases, mode `1002` for
///   presses, releases and **drags**, mode `1003` for every motion;
/// - a motion with no button held, under mode `1002`;
/// - the wheel's release;
/// - a button the encoding cannot carry (mode `9` carries buttons 1 to 3, the
///   X10-family encodings carry up to button 11, the SGR and urxvt families
///   up to button 15);
/// - a coordinate past the encoding's ceiling — 223 for X10, 2015 for
///   `1005`. The SGR, urxvt and pixel encodings have no ceiling.
pub fn encode_mouse(event: &MouseEvent, modes: &Modes) -> Option<Vec<u8>> {
    let tracking = modes.mouse_tracking;
    if tracking == MouseTracking::Off {
        return None;
    }
    let encoding = modes.mouse_encoding.effective();
    let sgr_family = matches!(
        encoding,
        MouseEncodingKind::Sgr | MouseEncodingKind::SgrPixel
    );

    // The tracking mode decides **whether** the event is reported at all.
    match event.kind {
        MouseEventKind::Press => {}
        MouseEventKind::Release | MouseEventKind::Wheel => {
            if tracking == MouseTracking::X10 {
                return None;
            }
        }
        MouseEventKind::Motion => {
            if !matches!(tracking, MouseTracking::Button | MouseTracking::Any) {
                return None;
            }
            if tracking == MouseTracking::Button && event.button.is_none() {
                return None;
            }
        }
    }

    // The wheel's release is not a report of its own.
    if event.kind == MouseEventKind::Release {
        let button = event.button?;
        if button.is_wheel() {
            return None;
        }
    }

    // The button has to be one the encoding can carry.
    if let Some(button) = event.button {
        let index = u32::from(button.index());
        let limit = if tracking == MouseTracking::X10 {
            3
        } else if matches!(
            encoding,
            MouseEncodingKind::Sgr | MouseEncodingKind::Urxvt | MouseEncodingKind::SgrPixel
        ) {
            15
        } else {
            11
        };
        if index > limit {
            return None;
        }
    }

    // The button code: the `+32` bias, the modifiers, the motion bit and the
    // button's own bits. Mode `9` carries **no** modifier bits — xterm's
    // `EmitButtonCode` writes `' ' + button` for the X10 compatibility mode
    // and the full code for every other.
    let mut code: u32 = 32;
    if tracking != MouseTracking::X10 {
        code += u32::from(event.mods.bits());
    }
    if event.kind == MouseEventKind::Motion {
        code += 32;
    }
    let button_bits = match (event.kind, event.button) {
        // A release in the X10 family does not say which button it was.
        (MouseEventKind::Release, _) if !sgr_family => 3,
        // A motion with no button held is the "no button" code.
        (MouseEventKind::Motion, None) => 3,
        (_, Some(button)) => u32::from(button.bits()),
        (_, None) => return None,
    };
    code += button_bits;

    // The SGR family says which button was released with a `m`; every other
    // family ends the report with an `M`.
    let final_byte = if event.kind == MouseEventKind::Release && sgr_family {
        b'm'
    } else {
        b'M'
    };

    match encoding {
        MouseEncodingKind::X10 => {
            if event.col > X10_MAX_COORDINATE || event.row > X10_MAX_COORDINATE {
                return None;
            }
            let mut out = Vec::with_capacity(6);
            out.extend_from_slice(b"\x1b[M");
            out.push(code as u8);
            out.push((event.col + 32) as u8);
            out.push((event.row + 32) as u8);
            Some(out)
        }
        MouseEncodingKind::Utf8 => {
            if event.col > UTF8_MAX_COORDINATE || event.row > UTF8_MAX_COORDINATE {
                return None;
            }
            let mut out = Vec::with_capacity(12);
            out.extend_from_slice(b"\x1b[M");
            out.extend_from_slice(&utf8(code));
            out.extend_from_slice(&utf8(event.col + 32));
            out.extend_from_slice(&utf8(event.row + 32));
            Some(out)
        }
        MouseEncodingKind::Sgr | MouseEncodingKind::Urxvt | MouseEncodingKind::SgrPixel => {
            let (x, y) = if encoding == MouseEncodingKind::SgrPixel {
                let (px, py) = event.px?;
                (px + 1, py + 1)
            } else {
                (event.col, event.row)
            };
            // The SGR family's button value starts at zero; the urxvt family
            // keeps the X10 encoding and prints it as a decimal.
            let value = if sgr_family { code - 32 } else { code };
            let mut out = Vec::with_capacity(24);
            out.extend_from_slice(b"\x1b[");
            if sgr_family {
                out.push(b'<');
            }
            out.extend_from_slice(value.to_string().as_bytes());
            out.push(b';');
            out.extend_from_slice(x.to_string().as_bytes());
            out.push(b';');
            out.extend_from_slice(y.to_string().as_bytes());
            out.push(final_byte);
            Some(out)
        }
    }
}

/// The value written as UTF-8, the way xterm's `1005` mode writes it.
///
/// A value below 128 is one byte, and a value above it is two — the two-byte
/// form reaches 2047, which is the ceiling of the `1005` coordinates.
fn utf8(value: u32) -> Vec<u8> {
    if value < 0x80 {
        vec![value as u8]
    } else {
        vec![0xC0 | (value >> 6) as u8, 0x80 | (value & 0x3F) as u8]
    }
}
