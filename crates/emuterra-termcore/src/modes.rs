//! ## One table, two readers
//!
//! The number a program sends (`CSI ? 1006 h`) and the state it changes are
//! kept **apart**: [`MODES`] is the table of numbers, and each row names the
//! [`Mode`] it controls. `set_mode` looks the number up in that table and the
//! `DECRQM` answer (`CSI ? 1006 $ p` → `CSI ? 1006 ; 1 $ y`) looks the state
//! up in the same table.
//!
//! That is the whole reason the table exists. The two used to be two hand-written lists — a `match`
//! in `parser.rs` and a second `match` for the query — and a mode could be in one and not in the
//! other, which is how a terminal ends up answering "not recognized" about a mode it changes, or
//! changing a mode it cannot answer for. A number that is not in the table is **ignored** and is
//! answered `0` ("not recognized"), which is what xterm's `ctlseqs` says a `DECRPM` value of `0`
//! means.
//!
//! ## Where the numbers come from
//!
//! | Mode | Source |
//! |------|--------|
//! | `4`, `20` | — |
//! | `1`, `5`, `6`, `7`, `12`, `25`, `45`, `47`, `1004`, `1006`, `1007`, `1015`, `1016`, `2004`, `2026` | `foot-ctlseqs(7)` and xterm's `ctlseqs` |
//! | `9`, `1000`, `1002`, `1003`, `1005`, `1047`, `1048`, `1049` | xterm's `ctlseqs` |
//! | `2027` | contour's *Terminal Unicode Core* spec (`\VtModeNum`), implemented by `foot` |
//!
//! **`1145` and `1146` are not here**, and that is a decision, not an oversight: no written source
//! defines them.
//!
//! `2028` is in the same position and is **not** in the table either: the
//! *Terminal Unicode Core* spec names `2027` only, and `foot-ctlseqs(7)`
//! lists `2027` and not `2028`.

/// How much of the mouse is reported to the program.
///
/// The four tracking modes are **one** value and not four flags, because a
/// program asks for one of them at a time and the answer to "is the mouse
/// being reported" has to be one thing. Setting any of them replaces the
/// others; resetting any of them stops the reporting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MouseTracking {
    /// Nothing is reported (`CSI ? 1000 l`).
    #[default]
    Off,
    /// Mode `9`: the legacy X10 protocol, presses only.
    X10,
    /// Mode `1000`: presses and releases.
    Normal,
    /// Mode `1002`: presses, releases and drags (motion with a button held).
    Button,
    /// Mode `1003`: every motion.
    Any,
}

/// The mouse encodings a program has asked for.
///
/// **A set and not one value**, because xterm lets a program ask for more
/// than one and resolves them by precedence: `1016` beats `1006` beats `1015`
/// beats `1005` beats the X10 encoding. The precedence is
/// [`MouseEncoding::effective`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MouseEncoding(u8);

impl MouseEncoding {
    /// Nothing has been asked for: the X10 encoding.
    pub const NONE: Self = Self(0);
    /// Mode `1005`: UTF-8 coordinates.
    pub const UTF8: Self = Self(1 << 0);
    /// Mode `1006`: SGR.
    pub const SGR: Self = Self(1 << 1);
    /// Mode `1015`: urxvt.
    pub const URXVT: Self = Self(1 << 2);
    /// Mode `1016`: SGR, in pixels.
    pub const SGR_PIXEL: Self = Self(1 << 3);

    /// Whether this set holds `other`.
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The set with `other` added.
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The set with `other` removed.
    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The encoding that would be used, by xterm's precedence.
    pub fn effective(self) -> MouseEncodingKind {
        if self.contains(Self::SGR_PIXEL) {
            MouseEncodingKind::SgrPixel
        } else if self.contains(Self::SGR) {
            MouseEncodingKind::Sgr
        } else if self.contains(Self::URXVT) {
            MouseEncodingKind::Urxvt
        } else if self.contains(Self::UTF8) {
            MouseEncodingKind::Utf8
        } else {
            MouseEncodingKind::X10
        }
    }
}

/// The encoding a mouse report is written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseEncodingKind {
    /// The legacy `ESC [ M Cb Cx Cy`.
    X10,
    /// `1005`: UTF-8 coordinates.
    Utf8,
    /// `1006`: SGR.
    Sgr,
    /// `1015`: urxvt.
    Urxvt,
    /// `1016`: SGR, in pixels.
    SgrPixel,
}

/// The modes this terminal knows.
///
/// Each variant is one **mode** and not one number: the numbers live in
/// [`MODES`]. A mode that had two numbers would still have one state, and
/// `DECRQM` for either number would answer the same.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Not a mode this terminal knows — `DECRQM` answers `0`.
    Unknown,
    /// `IRM` (ANSI `4`): printing shifts the cells to the right.
    Insert,
    /// `LNM` (ANSI `20`): `LF` is `CR LF`.
    Newline,
    /// `DECCKM` (`1`): the cursor keys send `SS3` sequences.
    CursorKeys,
    /// `DECSCNM` (`5`): reversed colours.
    ReverseVideo,
    /// `DECOM` (`6`): the cursor is relative to the margins.
    Origin,
    /// `DECAWM` (`7`): autowrap.
    Autowrap,
    /// `9`: the legacy X10 mouse, presses only.
    MouseLegacy,
    /// `12`: the server-side cursor blink (AT&T 610).
    ServerBlink,
    /// `DECTCEM` (`25`): the cursor is shown.
    CursorVisible,
    /// `DECRLM` (`45`): reversed order for horizontal scrolling.
    ReverseWrap,
    /// `47`: the alternate screen.
    AltScreen,
    /// `1000`: mouse clicks.
    MouseNormal,
    /// `1002`: mouse drags.
    MouseButton,
    /// `1003`: every mouse motion.
    MouseAny,
    /// `1004`: focus in/out reports.
    FocusEvents,
    /// `1005`: UTF-8 mouse coordinates.
    MouseUtf8,
    /// `1006`: SGR mouse.
    MouseSgr,
    /// `1007`: the alternate scroll wheel.
    AltScroll,
    /// `1015`: urxvt mouse.
    MouseUrxvt,
    /// `1016`: SGR pixel mouse.
    MouseSgrPixel,
    /// `1047`: the alternate screen, cleared on leave.
    AltScreenReset,
    /// `1048`: save/restore the cursor.
    ///
    /// **An action and not a state**: `CSI ? 1048 h` saves the cursor and
    /// `CSI ? 1048 l` restores it, and there is no "is the cursor saved"
    /// question to answer. `DECRQM` answers `0` for it.
    SaveCursor,
    /// `1049`: the alternate screen, cleared, with the cursor saved.
    AltScreenSaveCursor,
    /// `2004`: bracketed paste.
    BracketedPaste,
    /// `2026`: synchronised output.
    SyncOutput,
    /// `2027`: grapheme cluster processing.
    GraphemeClustering,
}

/// One row of the mode table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ModeSpec {
    /// The number as it appears in `SM`/`RM` or `DECSET`/`DECRST`.
    pub number: u16,
    /// Whether the number is a **private** one (`CSI ? N h`).
    pub private: bool,
    /// The mode the number controls.
    pub mode: Mode,
    /// Whether the mode has a state that can be reported.
    ///
    /// `false` for `1048` only: it saves and restores the cursor, and there
    /// is nothing to report about it.
    pub stateful: bool,
}

/// The mode table: every number the terminal understands.
///
/// **The one list.** `set_mode` reads it and `DECRQM` reads it, so a mode
/// cannot be answerable and unsettable.
pub const MODES: &[ModeSpec] = &[
    ModeSpec {
        number: 4,
        private: false,
        mode: Mode::Insert,
        stateful: true,
    },
    ModeSpec {
        number: 20,
        private: false,
        mode: Mode::Newline,
        stateful: true,
    },
    // The DEC private modes (`CSI ? N h` / `CSI ? N l`).
    ModeSpec {
        number: 1,
        private: true,
        mode: Mode::CursorKeys,
        stateful: true,
    },
    ModeSpec {
        number: 5,
        private: true,
        mode: Mode::ReverseVideo,
        stateful: true,
    },
    ModeSpec {
        number: 6,
        private: true,
        mode: Mode::Origin,
        stateful: true,
    },
    ModeSpec {
        number: 7,
        private: true,
        mode: Mode::Autowrap,
        stateful: true,
    },
    ModeSpec {
        number: 9,
        private: true,
        mode: Mode::MouseLegacy,
        stateful: true,
    },
    ModeSpec {
        number: 12,
        private: true,
        mode: Mode::ServerBlink,
        stateful: true,
    },
    ModeSpec {
        number: 25,
        private: true,
        mode: Mode::CursorVisible,
        stateful: true,
    },
    ModeSpec {
        number: 45,
        private: true,
        mode: Mode::ReverseWrap,
        stateful: true,
    },
    ModeSpec {
        number: 47,
        private: true,
        mode: Mode::AltScreen,
        stateful: true,
    },
    ModeSpec {
        number: 1000,
        private: true,
        mode: Mode::MouseNormal,
        stateful: true,
    },
    ModeSpec {
        number: 1002,
        private: true,
        mode: Mode::MouseButton,
        stateful: true,
    },
    ModeSpec {
        number: 1003,
        private: true,
        mode: Mode::MouseAny,
        stateful: true,
    },
    ModeSpec {
        number: 1004,
        private: true,
        mode: Mode::FocusEvents,
        stateful: true,
    },
    ModeSpec {
        number: 1005,
        private: true,
        mode: Mode::MouseUtf8,
        stateful: true,
    },
    ModeSpec {
        number: 1006,
        private: true,
        mode: Mode::MouseSgr,
        stateful: true,
    },
    ModeSpec {
        number: 1007,
        private: true,
        mode: Mode::AltScroll,
        stateful: true,
    },
    ModeSpec {
        number: 1015,
        private: true,
        mode: Mode::MouseUrxvt,
        stateful: true,
    },
    ModeSpec {
        number: 1016,
        private: true,
        mode: Mode::MouseSgrPixel,
        stateful: true,
    },
    ModeSpec {
        number: 1047,
        private: true,
        mode: Mode::AltScreenReset,
        stateful: true,
    },
    ModeSpec {
        number: 1048,
        private: true,
        mode: Mode::SaveCursor,
        stateful: false,
    },
    ModeSpec {
        number: 1049,
        private: true,
        mode: Mode::AltScreenSaveCursor,
        stateful: true,
    },
    ModeSpec {
        number: 2004,
        private: true,
        mode: Mode::BracketedPaste,
        stateful: true,
    },
    ModeSpec {
        number: 2026,
        private: true,
        mode: Mode::SyncOutput,
        stateful: true,
    },
    ModeSpec {
        number: 2027,
        private: true,
        mode: Mode::GraphemeClustering,
        stateful: true,
    },
];

/// The mode a number controls, or [`Mode::Unknown`].
///
/// `Unknown` is the answer for a number this terminal does not know, and it
/// is what makes `DECRQM` answer `0` for it.
pub fn mode_of(private: bool, number: u16) -> Mode {
    MODES
        .iter()
        .find(|spec| spec.private == private && spec.number == number)
        .map(|spec| spec.mode)
        .unwrap_or(Mode::Unknown)
}

/// What a `DECRQM` answer says about a mode.
///
/// The values are xterm's: `0` not recognized, `1` set, `2` reset, `3`
/// permanently set, `4` permanently reset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModeState {
    /// The mode is not one this terminal knows (`0`).
    Unknown,
    /// The mode is set (`1`).
    Set,
    /// The mode is reset (`2`).
    Reset,
    /// The mode cannot be reset (`3`).
    PermanentlySet,
    /// The mode cannot be set (`4`).
    PermanentlyReset,
}

impl ModeState {
    /// The number a `DECRPM` reply carries.
    pub fn value(self) -> u16 {
        match self {
            ModeState::Unknown => 0,
            ModeState::Set => 1,
            ModeState::Reset => 2,
            ModeState::PermanentlySet => 3,
            ModeState::PermanentlyReset => 4,
        }
    }
}

/// The state of a mode, read from the modes in force.
///
/// The two states this terminal can be in are `Set` and `Reset`;
/// `PermanentlySet` and `PermanentlyReset` are in the enum because xterm's
/// answer has them and a future read-only mode would need them, and **no
/// mode produces them today**.
pub fn mode_state(modes: &Modes, mode: Mode) -> ModeState {
    let on = |b: bool| {
        if b {
            ModeState::Set
        } else {
            ModeState::Reset
        }
    };
    match mode {
        Mode::Unknown => ModeState::Unknown,
        // An action, not a state: there is nothing to report about it.
        Mode::SaveCursor => ModeState::Unknown,
        Mode::Insert => on(modes.insert),
        Mode::Newline => on(modes.newline),
        Mode::CursorKeys => on(modes.cursor_keys),
        Mode::ReverseVideo => on(modes.reverse_video),
        Mode::Origin => on(modes.origin),
        Mode::Autowrap => on(modes.autowrap),
        Mode::MouseLegacy => on(modes.mouse_tracking == MouseTracking::X10),
        Mode::ServerBlink => on(modes.cursor_blink),
        Mode::CursorVisible => on(modes.cursor_visible),
        Mode::ReverseWrap => on(modes.reverse_wrap),
        Mode::AltScreen => on(modes.alt_screen),
        Mode::MouseNormal => on(modes.mouse_tracking == MouseTracking::Normal),
        Mode::MouseButton => on(modes.mouse_tracking == MouseTracking::Button),
        Mode::MouseAny => on(modes.mouse_tracking == MouseTracking::Any),
        Mode::FocusEvents => on(modes.focus_events),
        Mode::MouseUtf8 => on(modes.mouse_encoding.contains(MouseEncoding::UTF8)),
        Mode::MouseSgr => on(modes.mouse_encoding.contains(MouseEncoding::SGR)),
        Mode::AltScroll => on(modes.alt_scroll),
        Mode::MouseUrxvt => on(modes.mouse_encoding.contains(MouseEncoding::URXVT)),
        Mode::MouseSgrPixel => on(modes.mouse_encoding.contains(MouseEncoding::SGR_PIXEL)),
        Mode::AltScreenReset => on(modes.alt_screen),
        Mode::AltScreenSaveCursor => on(modes.alt_screen),
        Mode::BracketedPaste => on(modes.bracketed_paste),
        Mode::SyncOutput => on(modes.sync_output),
        Mode::GraphemeClustering => on(modes.grapheme_clustering),
    }
}

/// The set of active modes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Modes {
    /// `IRM` (SGR mode 4): printing pushes cells to the right.
    pub insert: bool,
    /// `DECOM` (6): the cursor is relative to the `DECSTBM` region.
    pub origin: bool,
    /// `DECAWM` (7): autowrap.
    pub autowrap: bool,
    /// `LNM` (20): `LF` is `CR LF`.
    pub newline: bool,
    /// `DECANM` (DECTCEM, 25): the cursor is shown.
    pub cursor_visible: bool,
    /// `DECSCNM` (5): reverse colours of the whole screen.
    pub reverse_video: bool,
    /// `DECRLM` (45): reversed order for horizontal scrolling.
    pub reverse_wrap: bool,
    /// The alternate screen is in use.
    pub alt_screen: bool,
    /// `DECOM`/`DECSC` has saved `origin` in `saved_cursor`.
    pub cursor_blink: bool,
    /// `2004`: bracketed paste.
    pub bracketed_paste: bool,
    /// `2026`: synchronised output (the renderer waits).
    pub sync_output: bool,
    /// `DECCKM` (1): the cursor keys send `SS3` sequences.
    pub cursor_keys: bool,
    /// How much of the mouse is reported.
    pub mouse_tracking: MouseTracking,
    /// Which mouse encodings were asked for.
    pub mouse_encoding: MouseEncoding,
    /// `1004`: focus in/out reports.
    pub focus_events: bool,
    /// `1007`: the alternate scroll wheel.
    pub alt_scroll: bool,
    /// `2027`: grapheme cluster processing.
    pub grapheme_clustering: bool,
}

impl Default for Modes {
    /// The default state after `RIS` (`ESC c`).
    ///
    /// `autowrap` and `cursor_visible` are **on**: those are the only two
    /// defaults that are on in DEC VT compatibility. An implementation that
    /// starts from `Default::default()` on `bool` fields — everything off — is a
    /// terminal in which no row will ever wrap, and that does not fail in any
    /// test that never sends more characters than the width.
    ///
    /// `cursor_blink` is on as well, because mode `12` ("cursor blink",
    /// AT&T 610) is **on** in a fresh terminal: `DECRQM` for `12` answers
    /// `1` before a program says anything. The three modes that are off by
    /// default (`1004`, `1007`, `2027`) are the ones a program asks for.
    fn default() -> Self {
        Modes {
            insert: false,
            origin: false,
            autowrap: true,
            newline: false,
            cursor_visible: true,
            reverse_video: false,
            reverse_wrap: false,
            alt_screen: false,
            cursor_blink: true,
            bracketed_paste: false,
            sync_output: false,
            cursor_keys: false,
            mouse_tracking: MouseTracking::Off,
            mouse_encoding: MouseEncoding::NONE,
            focus_events: false,
            alt_scroll: false,
            grapheme_clustering: false,
        }
    }
}
