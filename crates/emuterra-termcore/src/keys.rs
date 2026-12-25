//! ## What this file is for
//!
//! The other direction of a terminal's input path: `parser.rs` turns the bytes a program writes
//! **into** a grid, and this turns the key a person presses into the bytes that program is waiting
//! for. `bash` checks for `0x03` on Ctrl+C, `readline` binds `0x7f` to backward-delete-character,
//! `tmux` matches `CSI [ A` byte for byte. An encoder that is "close" produces a terminal that
//! looks right while the user is typing and is not right.
//!
//! ## The table, and where it comes from
//!
//! The table is **xterm's**, not ours. xterm has been the reference
//! implementation since 1984 and its control sequences are in
//! `ctlseqs.ms` (Thomas Dickey, "X Term Control Sequences"), which is where
//! every rule below is cited from. Two reasons for copying rather than
//! inventing:
//!
//! 1. The programs that have to work were written against xterm's bytes. A
//!    "nicer" encoding is a compatibility break, not an improvement.
//! 2. An invented encoding is unverifiable. `CSI 1;5A` for Ctrl+Up is a claim
//!    that can be checked against a document; "it felt right" is not.
//!
//! **This is not the kitty keyboard protocol.** Full kitty negotiation is not implemented and would go in
//! the same place: the server advertises support and the same [`Key`] is encoded differently. What
//! is here is the legacy VT encoding that every program understands without asking.
//!
//! ## The one rule that explains half the table: Ctrl is subtraction
//!
//! For a letter, Ctrl+`x` is the byte `x - 'a' + 1`: `a`→0x01 … `c`→0x03 …
//! `z`→0x1A. That is not a table, it is an arithmetic identity, and the
//! punctuation that follows it is the same identity carried past the letters:
//! `@` and space are 0x00, `[` is ESC, `\`→0x1C, `]`→0x1D, `^`→0x1E, `_`→0x1F.
//! The one exception is `?`, which is DEL (0x7F) and not 0x1B, because `?` is
//! the character *shifted `/` sits on* in a US layout and DEL is what the user
//! meant.
//!
//! ## Why nothing is guessed
//!
//! [`encode`] answers `Option<Vec<u8>>` and the `None` arm is the point. A
//! combination this table does not define — Ctrl+`1`, Ctrl+Enter, F13, a
//! control character arriving as a [`KeyCode::Char`] — returns `None`, and the
//! caller decides. Inventing a plausible byte would be worse than refusing:
//! Ctrl+Enter sent as CR is a **false statement about what the user pressed**,
//! and a shell that runs the command on it has done something the user did not
//! ask for. Every such refusal is listed in the table below.
//!
//! ## The byte constants are protocol constants
//!
//! `ESC`=0x1B, `CR`=0x0D, `HT`=0x09, `DEL`=0x7F and the two introducers `CSI` (`[`) and `SS3` (`O`)
//! are given by ECMA-48 and by what programs expect on the wire.
//!
//! ## Where `None` is returned — the complete list
//!
//! | Key | Why |
//! |-----|-----|
//! | [`KeyCode::Char`]`(c)` where `c` is a control character | a control byte is not something a keyboard presses; sending it raw on top of CR/LF/HT corrupts the line |
//! | Ctrl+`c` for a `c` with no classic byte (`1`, `-`, `;`, `,`, `.`, `/`, any non-ASCII) | the identity above does not reach it and nothing else is defined |
//! | Ctrl on [`KeyCode::Enter`], [`KeyCode::Tab`], [`KeyCode::BackTab`], [`KeyCode::Backspace`], [`KeyCode::Escape`] | no Ctrl form exists; the unmodified byte would claim a key the user did not press |
//! | Ctrl+Alt on a character Ctrl cannot encode | `ESC ESC <byte>` would read as three keys |
//! | [`KeyCode::F`] outside `1..=12` | F0 is not a key, F13+ is outside this table (kitty protocol territory) |
//! | [`KeyCode::Menu`] | a terminal has no bytes for "the menu of this row"; the window gives the key its meaning |

/// ESC (0x1B) — ECMA-48 the design, and the byte every escape sequence opens
/// with.
const ESC: u8 = 0x1B;

/// CR (0x0D) — carriage return. What Enter sends, and what a pty line discipline
/// expects as "the line is over".
const CR: u8 = 0x0D;

/// HT (0x09) — horizontal tab. What Tab sends.
const HT: u8 = 0x09;

/// DEL (0x7F) — what Backspace and Ctrl+`?` send.
///
/// **Not** BS (0x08). A pty in canonical mode with `erase = ^?` deletes on DEL;
/// the two terminals that disagree here are indistinguishable until a user
/// presses Backspace in `readline`.
const DEL: u8 = 0x7F;

/// `[` — the byte after ESC that introduces a **CSI** sequence.
const CSI: u8 = b'[';

/// F1..F4 are the only keys that still use it.
const SS3: u8 = b'O';

/// `~` — the final byte of the numeric CSI forms (`CSI 2~`, `CSI 24~`).
const TILDE: u8 = b'~';

/// `;` — the parameter separator inside a CSI sequence.
const SEMICOLON: u8 = b';';

/// `1` — the digit the numeric CSI forms are written with, and the base of the
/// modifier parameter.
const ONE: u8 = b'1';

/// A key as the platform layer delivers it: a code plus the modifiers held.
///
/// The four fields are separate and the struct is not `#[non_exhaustive]`: a
/// frontend builds it, [`encode`] consumes it, and nothing in between may
/// reinterpret what the platform reported.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    /// Which key was pressed.
    pub code: KeyCode,
    /// Shift was held. **Meaningless for [`KeyCode::Char`]:** the keyboard layout
    /// has already produced the shifted character, and passing shift separately
    /// would let a caller encode `A` as `a`.
    pub shift: bool,
    /// Ctrl (or the platform's Command/Control) was held.
    pub ctrl: bool,
    /// Alt (or the platform's Option) was held. Encoded as the `ESC` prefix,
    /// the way a terminal has encoded Meta since 1984.
    pub alt: bool,
}

/// Which key was pressed.
///
/// `F(u8)` covers F1..F12; the number is the function key's own number and not
/// an index into a list, so a caller that receives 13 gets [`encode`] returning
/// `None` instead of a guess.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyCode {
    /// A character, already resolved through the keyboard layout.
    Char(char),
    /// Return/Enter → CR.
    Enter,
    /// Tab → HT.
    Tab,
    /// Shift+Tab → `CSI Z`.
    BackTab,
    /// Backspace → DEL.
    Backspace,
    /// Escape → ESC.
    Escape,
    Up,
    Down,
    Left,
    Right,
    /// Home → `CSI H` (with a modifier: `CSI 1 ; m H`).
    Home,
    /// End → `CSI F` (with a modifier: `CSI 1 ; m F`).
    End,
    /// Page Up → `CSI 5~`.
    PageUp,
    /// Page Down → `CSI 6~`.
    PageDown,
    /// Insert → `CSI 2~`.
    Insert,
    /// Delete → `CSI 3~`.
    Delete,
    /// The **Menu** key — the context-menu key of a PC keyboard.
    ///
    /// It has **no** VT sequence: a terminal has no bytes for "the menu of this
    /// row", and sending something else would put bytes into the program that
    /// the person never typed. [`encode`] answers `None` for it, and the
    /// **window** is what gives the key its meaning — the row's menu, the same
    /// way `Shift+F10` does.
    Menu,
    /// F1..F12. Anything else has no encoding here.
    F(u8),
}

impl Key {
    /// The key a **name** says: `ctrl+c`, `up`, `shift+tab`, `f10`, `alt+x`.
    ///
    /// The modifiers come first, in any order, and case is ignored. A plain
    /// character needs `ctrl+` or `alt+`: text is typed, not named. `None` is
    /// a name this table does not have.
    pub fn from_name(name: &str) -> Option<Key> {
        let mut key = Key {
            code: KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        };
        let name = name.trim().to_ascii_lowercase();
        let mut rest = name.as_str();
        loop {
            let (held, after) = if let Some(after) = rest.strip_prefix("ctrl+") {
                (&mut key.ctrl, after)
            } else if let Some(after) = rest.strip_prefix("alt+") {
                (&mut key.alt, after)
            } else if let Some(after) = rest.strip_prefix("shift+") {
                (&mut key.shift, after)
            } else {
                break;
            };
            if std::mem::replace(held, true) {
                return None;
            }
            rest = after;
        }
        key.code = match rest {
            "enter" | "return" => KeyCode::Enter,
            "tab" if key.shift => KeyCode::BackTab,
            "tab" => KeyCode::Tab,
            "escape" | "esc" => KeyCode::Escape,
            "backspace" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "insert" => KeyCode::Insert,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" | "pgup" => KeyCode::PageUp,
            "pagedown" | "pgdn" => KeyCode::PageDown,
            "space" if key.ctrl || key.alt => KeyCode::Char(' '),
            other => {
                let mut chars = other.chars();
                match (chars.next(), chars.as_str()) {
                    (Some(c), "") if (key.ctrl || key.alt) && !key.shift => KeyCode::Char(c),
                    (Some('f'), number) => {
                        KeyCode::F(number.parse().ok().filter(|n| (1..=12).contains(n))?)
                    }
                    _ => return None,
                }
            }
        };
        encode(key).map(|_| key)
    }
}

/// The VT byte sequence for `key`, or `None` when this table does not define one.
///
/// `None` is a real answer and the caller must handle it; see the module
/// documentation for the complete list of what returns it.
pub fn encode(key: Key) -> Option<Vec<u8>> {
    let Key {
        code,
        shift,
        ctrl,
        alt,
    } = key;

    match code {
        // `shift` is dropped on purpose: the layout already folded it into `c`.
        KeyCode::Char(c) => encode_char(c, ctrl, alt),

        KeyCode::Enter => with_alt(vec![CR], alt, ctrl),
        KeyCode::Tab => with_alt(vec![HT], alt, ctrl),
        KeyCode::Backspace => with_alt(vec![DEL], alt, ctrl),
        KeyCode::Escape => with_alt(vec![ESC], alt, ctrl),
        // BackTab is the one `CSI <letter>` key that takes no modifier: xterm
        // has no `CSI 1 ; m Z` form for it. Alt+Shift+Tab keeps the ESC prefix,
        // Ctrl has no form at all.
        KeyCode::BackTab => {
            if ctrl {
                None
            } else {
                let body = csi(vec![b'Z']);
                Some(if alt { prefix_esc(body) } else { body })
            }
        }

        // xterm: "CSI A" plain, "CSI 1; modifier A" modified.
        KeyCode::Up => Some(csi_letter(b'A', shift, ctrl, alt)),
        KeyCode::Down => Some(csi_letter(b'B', shift, ctrl, alt)),
        KeyCode::Right => Some(csi_letter(b'C', shift, ctrl, alt)),
        KeyCode::Left => Some(csi_letter(b'D', shift, ctrl, alt)),
        KeyCode::Home => Some(csi_letter(b'H', shift, ctrl, alt)),
        KeyCode::End => Some(csi_letter(b'F', shift, ctrl, alt)),

        // xterm: "CSI 2 ~" plain, "CSI 2; modifier ~" modified.
        KeyCode::Insert => Some(csi_tilde(2, shift, ctrl, alt)),
        KeyCode::Delete => Some(csi_tilde(3, shift, ctrl, alt)),
        KeyCode::PageUp => Some(csi_tilde(5, shift, ctrl, alt)),
        KeyCode::PageDown => Some(csi_tilde(6, shift, ctrl, alt)),

        // The **Menu** key: a terminal has no bytes for it, and the window is
        // what gives it its meaning.
        KeyCode::Menu => None,

        KeyCode::F(n) => function_key(n, shift, ctrl, alt),
    }
}

/// Encodes a key using the terminal's current cursor-key mode.
///
/// The application cursor mode changes the four arrow keys, Home and End from
/// CSI to SS3.
/// Keeping this at the byte-producing boundary means callers (including macro
/// recording) observe exactly the bytes written to the PTY.
pub fn encode_with_cursor_mode(key: Key, application_cursor: bool) -> Option<Vec<u8>> {
    if application_cursor && !key.ctrl && !key.alt && !key.shift {
        let suffix = match key.code {
            KeyCode::Up => Some(b'A'),
            KeyCode::Down => Some(b'B'),
            KeyCode::Right => Some(b'C'),
            KeyCode::Left => Some(b'D'),
            // xterm sends Home and End in the same mode as the arrows: vim's
            // terminfo (`khome=\EOH`, `kend=\EOF`) knows only this form, and
            // `CSI H` reached it as a lone ESC that left Insert mode.
            KeyCode::Home => Some(b'H'),
            KeyCode::End => Some(b'F'),
            _ => None,
        };
        if let Some(suffix) = suffix {
            return Some(vec![ESC, b'O', suffix]);
        }
    }
    encode(key)
}

/// The bytes for one character, without the surrounding [`Key`].
///
/// Same table as [`encode`] for [`KeyCode::Char`], and the two are asserted to
/// agree — a frontend that has a `char` does not need to build a `Key` first.
pub fn encode_char(c: char, ctrl: bool, alt: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(8);
    if alt {
        // Meta prefix. It goes **before** the control byte, so AltGr (Ctrl+Alt
        // on one key) arrives as ESC then ETX and not as something else.
        out.push(ESC);
    }
    if ctrl {
        out.push(control_byte(c)?);
    } else {
        // A control character is not a key. Refusing it is what stops a
        // frontend that forwards untranslated scancodes from writing a bare LF
        // into the line the user is editing.
        if c.is_control() {
            return None;
        }
        let mut buf = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    Some(out)
}

/// Whether `b` is a byte a **Ctrl+letter** key produces: `0x01..=0x1A`, or DEL.
///
/// The exclusions are deliberate and fall into three groups:
/// `0x00` is Ctrl+space (NUL, not a letter), `0x1B..=0x1F` are Ctrl+`[ \ ] ^ _`
/// and the Escape key itself, and everything above `0x7F` is ordinary text. So
/// this answers "did a letter key collapse to a control byte", which is what a
/// caller needs in order to decide whether a key can interrupt a running
/// program — not "is this byte a C0 control", which would need those five bytes.
pub fn is_control_byte(b: u8) -> bool {
    (0x01..=0x1A).contains(&b) || b == DEL
}

/// The one-byte result of Ctrl+`c`, or `None` when the identity does not reach it.
///
/// | `c` | byte | name |
/// |-----|------|------|
/// | `a`..`z` | `0x01`..`0x1A` | the identity `c - 'a' + 1`, carried past the alphabet by the punctuation below |
/// | `A`..`Z` | same as the lowercase letter | Ctrl+Shift+C must interrupt exactly like Ctrl+C |
/// | `@`, space | `0x00` | NUL |
/// | `[` | `0x1B` | ESC |
/// | `\` | `0x1C` | FS |
/// | `]` | `0x1D` | GS |
/// | `^` | `0x1E` | RS |
/// | `_` | `0x1F` | US |
/// | `?` | `0x7F` | DEL |
fn control_byte(c: char) -> Option<u8> {
    let code: u32 = match c {
        'a'..='z' => c as u32 - 'a' as u32 + 1,
        'A'..='Z' => c as u32 - 'A' as u32 + 1,
        '@' | ' ' => 0x00,
        '[' => ESC as u32,
        '\\' => 0x1C,
        ']' => 0x1D,
        '^' => 0x1E,
        '_' => 0x1F,
        '?' => DEL as u32,
        _ => return None,
    };
    Some(code as u8)
}

/// The xterm modifier parameter: `1 + shift + 2*alt + 4*ctrl`.
///
/// The `1` is what makes an unmodified key `1`, which is why a sequence with no
/// modifier is written **without** the parameter at all rather than as `1`.
fn modifier(shift: bool, ctrl: bool, alt: bool) -> u8 {
    1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl)
}

/// Wraps a plain single-byte key in the ESC prefix when Alt is held.
///
/// Returns `None` when Ctrl is held: Enter, Tab, Backspace, Escape and BackTab
/// have no Ctrl form in this table, and sending the unmodified byte would
/// report a key the user did not press.
fn with_alt(body: Vec<u8>, alt: bool, ctrl: bool) -> Option<Vec<u8>> {
    if ctrl {
        return None;
    }
    Some(if alt { prefix_esc(body) } else { body })
}

/// `ESC` followed by `body` — the Meta encoding, from 1984 to this day.
fn prefix_esc(body: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 1);
    out.push(ESC);
    out.extend_from_slice(&body);
    out
}

/// `ESC [` — the two bytes every CSI sequence starts with.
fn csi(body: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 2);
    out.push(ESC);
    out.push(CSI);
    out.extend_from_slice(&body);
    out
}

/// `CSI <letter>`, or `CSI 1 ; <modifier> <letter>` when a modifier is held.
///
/// With no modifier the parameter is **absent**, not `1`: `CSI A` and
/// `CSI 1;1A` are different byte strings, and a program that compares bytes
/// only accepts the first.
fn csi_letter(letter: u8, shift: bool, ctrl: bool, alt: bool) -> Vec<u8> {
    let mut body = Vec::with_capacity(6);
    if shift || ctrl || alt {
        body.push(ONE);
        body.push(SEMICOLON);
        body.push(b'0' + modifier(shift, ctrl, alt));
    }
    body.push(letter);
    csi(body)
}

/// `CSI <number> ~`, or `CSI <number> ; <modifier> ~` when a modifier is held.
///
/// The parameter goes **between** the number and the `~`, which is the one
/// place a hand-written encoder gets it wrong: `CSI 3;5~` is Ctrl+Delete and
/// `CSI 35~` is not a sequence anything recognises.
fn csi_tilde(number: u8, shift: bool, ctrl: bool, alt: bool) -> Vec<u8> {
    let mut body = Vec::with_capacity(6);
    push_decimal(&mut body, number);
    if shift || ctrl || alt {
        body.push(SEMICOLON);
        body.push(b'0' + modifier(shift, ctrl, alt));
    }
    body.push(TILDE);
    csi(body)
}

/// Appends `n` as its decimal digits.
///
/// Not `b'0' + n`: the numbers in this table run to 24, and `b'0' + 24` is
/// `0x48` — the letter `H`, not the two characters `2` and `4`.
fn push_decimal(out: &mut Vec<u8>, n: u8) {
    if n >= 10 {
        out.push(b'0' + n / 10);
    }
    out.push(b'0' + n % 10);
}

/// F1..F12.
///
/// F1..F4 are the SS3 letters `ESC O P/Q/R/S` — VT52 heritage, and not the
/// `CSI 11~`..`CSI 14~` some other emulator sends. Modified, they switch to
/// `CSI 1 ; modifier P/Q/R/S`, because the SS3 form has nowhere to put a
/// parameter.
///
/// F5..F12 are the `~` forms, and their numbers are **not** `n + 10`: F6 is 17,
/// not 16, F11 is 23, not 21. That irregularity is in xterm and is the reason
/// this table is written out rather than computed.
fn function_key(n: u8, shift: bool, ctrl: bool, alt: bool) -> Option<Vec<u8>> {
    let final_byte: u8 = match n {
        1 => b'P',
        2 => b'Q',
        3 => b'R',
        4 => b'S',
        _ => return Some(csi_tilde(function_key_number(n)?, shift, ctrl, alt)),
    };
    if shift || ctrl || alt {
        // The modified form is a CSI letter sequence, the same shape as the
        // cursor keys — one place, not two.
        return Some(csi_letter(final_byte, shift, ctrl, alt));
    }
    Some(vec![ESC, SS3, final_byte])
}

/// The xterm `CSI <number>~` number of F5..F12, or `None` for anything else.
///
/// A `match` and not arithmetic: `F(n) + 10` is right for F5, F7, F8, F9, F10
/// and wrong for the other four.
fn function_key_number(n: u8) -> Option<u8> {
    Some(match n {
        5 => 15,
        6 => 17,
        7 => 18,
        8 => 19,
        9 => 20,
        10 => 21,
        11 => 23,
        12 => 24,
        _ => return None,
    })
}
