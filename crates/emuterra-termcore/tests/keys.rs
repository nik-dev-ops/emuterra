//! ## What is being proved here
//!
//! That a physical key becomes **exactly** the bytes xterm sends, and that a key
//! with no defined encoding says so with `None` instead of a guess. The whole
//! table is checked value by value, because the failure mode of an encoder is
//! silent: a wrong byte reaches the shell, the shell answers "command not
//! found", and nothing anywhere says the terminal is wrong.
//!
//! ## Why this file pulls `src/keys.rs` in with `#[path]`
//!
//! `lib.rs` declares `mod keys;` privately and re-exports the two types only,
//! so `encode` is not reachable through the crate root yet. Rather than edit a
//! file, the module is **compiled from its real source**
//! into this test binary:
//!
//! ```ignore
//! #[path = "../src/keys.rs"] mod keys;
//! ```
//!
//! Two things follow, and both are wanted. The tests exercise the same file the
//! crate compiles — there is no second copy to drift — and they prove the module
//! is **self-contained**: it names nothing from the crate around it, which is
//! what makes it includable at all.

#[path = "../src/keys.rs"]
mod keys;

use keys::{encode, encode_char, is_control_byte, Key, KeyCode};

/// A key with no modifier held.
fn plain(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A key with exactly the named modifiers held.
fn with(code: KeyCode, shift: bool, ctrl: bool, alt: bool) -> Key {
    Key {
        code,
        shift,
        ctrl,
        alt,
    }
}

/// The bytes of a key that must have an encoding.
fn sent(key: Key) -> Vec<u8> {
    encode(key).unwrap_or_else(|| panic!("this key must have a defined VT encoding: {key:?}"))
}

/// Shorthand for "these are the bytes of this escape sequence".
fn seq(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

// ---------------------------------------------------------------- plain text

#[test]
fn a_printable_letter_is_its_own_byte() {
    assert_eq!(sent(plain(KeyCode::Char('a'))), vec![0x61]);
    assert_eq!(sent(plain(KeyCode::Char('z'))), vec![0x7A]);
    assert_eq!(sent(plain(KeyCode::Char('7'))), vec![0x37]);
}

#[test]
fn a_character_outside_ascii_is_its_utf8_bytes() {
    assert_eq!(
        sent(plain(KeyCode::Char('\u{00F6}'))),
        "\u{00F6}".as_bytes()
    );
    assert_eq!(
        sent(plain(KeyCode::Char('\u{65E5}'))),
        "\u{65E5}".as_bytes()
    );
    assert_eq!(
        sent(plain(KeyCode::Char('\u{1F642}'))),
        "\u{1F642}".as_bytes(),
        "a four-byte emoji is four bytes on the wire, one character to the shell"
    );
}

#[test]
fn shift_on_a_character_is_already_in_the_character() {
    // The keyboard layout has produced `A` before the encoder is asked; sending
    // `a` here would make Shift+A type a lowercase letter.
    assert_eq!(
        sent(with(KeyCode::Char('A'), true, false, false)),
        vec![0x41]
    );
    assert_eq!(
        sent(with(KeyCode::Char('A'), true, false, false)),
        sent(plain(KeyCode::Char('A'))),
        "shift on `Char` may not change one byte"
    );
}

// ------------------------------------------------- the control keys (C0/DEL)

#[test]
fn enter_is_carriage_return() {
    assert_eq!(
        sent(plain(KeyCode::Enter)),
        vec![0x0D],
        "a pty line discipline expects CR; a bare LF moves the parser down a line \
         and leaves the shell printing into the wrong column"
    );
}

#[test]
fn tab_is_horizontal_tab() {
    assert_eq!(sent(plain(KeyCode::Tab)), vec![0x09]);
}

#[test]
fn backspace_is_delete_0x7f_and_not_0x08() {
    assert_eq!(
        sent(plain(KeyCode::Backspace)),
        vec![0x7F],
        "DEL is what readline and bash expect; BS (0x08) makes some programs beep"
    );
    assert_ne!(
        sent(plain(KeyCode::Backspace)),
        vec![0x08],
        "this is the single most visible difference between two terminal emulators"
    );
}

#[test]
fn escape_is_the_escape_byte() {
    assert_eq!(sent(plain(KeyCode::Escape)), vec![0x1B]);
}

#[test]
fn back_tab_is_csi_z() {
    assert_eq!(
        sent(plain(KeyCode::BackTab)),
        seq("\x1b[Z"),
        "Shift+Tab is `CSI Z`; it is what `bind \\e[Z beginning-of-history` listens for"
    );
}

// --------------------------------------------------------- arrows, Home, End

#[test]
fn the_four_arrows_are_their_three_byte_csi_forms() {
    for (code, letter) in [
        (KeyCode::Up, 'A'),
        (KeyCode::Down, 'B'),
        (KeyCode::Right, 'C'),
        (KeyCode::Left, 'D'),
    ] {
        assert_eq!(
            sent(plain(code)),
            seq(&format!("\x1b[{letter}")),
            "a plain arrow is the classic three-byte form, never `CSI 1;1A`"
        );
    }
}

#[test]
fn home_is_csi_h_and_end_is_csi_f() {
    assert_eq!(sent(plain(KeyCode::Home)), seq("\x1b[H"));
    assert_eq!(sent(plain(KeyCode::End)), seq("\x1b[F"));
}

#[test]
fn every_arrow_carries_the_modifier_parameter_the_xterm_way() {
    // xterm: `CSI 1 ; modifier A`, modifier = 1 + shift + 2*alt + 4*ctrl.
    for (shift, ctrl, alt, mod_parameter) in [
        (false, true, false, 5),
        (true, false, false, 2),
        (false, false, true, 3),
        (true, true, false, 6),
        (true, false, true, 4),
        (false, true, true, 7),
        (true, true, true, 8),
    ] {
        assert_eq!(
            sent(with(KeyCode::Up, shift, ctrl, alt)),
            seq(&format!("\x1b[1;{mod_parameter}A")),
            "shift={shift} ctrl={ctrl} alt={alt} must be modifier {mod_parameter}"
        );
    }
}

#[test]
fn the_modifier_parameter_is_the_same_for_every_cursor_key() {
    let expected = "\x1b[1;5C";
    assert_eq!(
        sent(with(KeyCode::Right, false, true, false)),
        seq(expected)
    );
    assert_eq!(
        sent(with(KeyCode::Left, false, true, false)),
        seq("\x1b[1;5D")
    );
    assert_eq!(
        sent(with(KeyCode::Down, false, true, false)),
        seq("\x1b[1;5B")
    );
    assert_eq!(
        sent(with(KeyCode::Home, false, true, false)),
        seq("\x1b[1;5H")
    );
    assert_eq!(
        sent(with(KeyCode::End, false, true, false)),
        seq("\x1b[1;5F")
    );
}

#[test]
fn a_key_with_no_modifier_never_gets_the_parameter_one() {
    // `CSI 1;1A` is a different string from `CSI A`, and `CSI 3;1~` from
    // `CSI 3~`: a program that compares bytes only accepts the short form.
    for (code, expected) in [
        (KeyCode::Up, "\x1b[A"),
        (KeyCode::Down, "\x1b[B"),
        (KeyCode::Left, "\x1b[D"),
        (KeyCode::Right, "\x1b[C"),
        (KeyCode::Home, "\x1b[H"),
        (KeyCode::End, "\x1b[F"),
        (KeyCode::Insert, "\x1b[2~"),
        (KeyCode::Delete, "\x1b[3~"),
        (KeyCode::PageUp, "\x1b[5~"),
        (KeyCode::PageDown, "\x1b[6~"),
        (KeyCode::F(1), "\x1bOP"),
        (KeyCode::F(5), "\x1b[15~"),
    ] {
        let obtained = sent(plain(code));
        assert!(
            !obtained.windows(3).any(|w| w == b";1"),
            "{code:?} with no modifier must not carry `;1`"
        );
        assert_eq!(obtained, seq(expected), "the short form of {code:?}");
    }
}

// ------------------------------------------------ the numeric CSI `~` keys

#[test]
fn insert_delete_and_the_page_keys_are_their_csi_tilde_forms() {
    assert_eq!(sent(plain(KeyCode::Insert)), seq("\x1b[2~"));
    assert_eq!(sent(plain(KeyCode::Delete)), seq("\x1b[3~"));
    assert_eq!(sent(plain(KeyCode::PageUp)), seq("\x1b[5~"));
    assert_eq!(sent(plain(KeyCode::PageDown)), seq("\x1b[6~"));
}

#[test]
fn the_menu_key_has_no_bytes_with_or_without_a_modifier() {
    for (shift, ctrl, alt) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        assert_eq!(
            keys::encode(with(KeyCode::Menu, shift, ctrl, alt)),
            None,
            "the Menu key is the window's, not the program's"
        );
    }
}

#[test]
fn a_modified_numeric_key_puts_the_modifier_after_the_number() {
    assert_eq!(
        sent(with(KeyCode::Delete, false, true, false)),
        seq("\x1b[3;5~"),
        "Ctrl+Delete is `CSI 3 ; 5 ~` — the parameter goes between the number and `~`"
    );
    assert_eq!(
        sent(with(KeyCode::Insert, true, false, false)),
        seq("\x1b[2;2~")
    );
    assert_eq!(
        sent(with(KeyCode::PageUp, false, false, true,)),
        seq("\x1b[5;3~")
    );
    assert_eq!(
        sent(with(KeyCode::PageDown, true, true, false)),
        seq("\x1b[6;6~")
    );
}

// --------------------------------------------------------------- F1 .. F12

#[test]
fn f1_to_f4_are_ss3_letters() {
    // The SS3 form, not the `CSI 11~` one: that is VT52-era F1..F4 and the two
    // are not interchangeable on a program that compares bytes.
    assert_eq!(sent(plain(KeyCode::F(1))), seq("\x1bOP"));
    assert_eq!(sent(plain(KeyCode::F(2))), seq("\x1bOQ"));
    assert_eq!(sent(plain(KeyCode::F(3))), seq("\x1bOR"));
    assert_eq!(sent(plain(KeyCode::F(4))), seq("\x1bOS"));
}

#[test]
fn f5_to_f12_are_the_csi_tilde_forms_with_their_documented_numbers() {
    // The numbers are not `n + 10`: F6 is 17 and not 16, F11 is 23 and not 21.
    // xterm's list is the only authority.
    for (n, number) in [
        (5, 15),
        (6, 17),
        (7, 18),
        (8, 19),
        (9, 20),
        (10, 21),
        (11, 23),
        (12, 24),
    ] {
        assert_eq!(
            sent(plain(KeyCode::F(n))),
            seq(&format!("\x1b[{number}~")),
            "F{n} is `CSI {number}~`"
        );
    }
}

#[test]
fn a_modified_f1_to_f4_switches_to_the_csi_letter_form() {
    // xterm: `CSI 1 ; modifier P` for a modified F1 — the SS3 form carries no
    // parameter, so the modifier can only be expressed the other way.
    assert_eq!(
        sent(with(KeyCode::F(1), true, false, false)),
        seq("\x1b[1;2P")
    );
    assert_eq!(
        sent(with(KeyCode::F(4), false, true, false)),
        seq("\x1b[1;5S")
    );
}

#[test]
fn a_modified_f5_to_f12_puts_the_modifier_after_the_number() {
    assert_eq!(
        sent(with(KeyCode::F(5), true, false, false)),
        seq("\x1b[15;2~")
    );
    assert_eq!(
        sent(with(KeyCode::F(12), false, true, false)),
        seq("\x1b[24;5~")
    );
}

// -------------------------------------------------------------- Ctrl + letter

#[test]
fn ctrl_plus_a_letter_is_its_control_byte() {
    assert_eq!(
        sent(with(KeyCode::Char('a'), false, true, false)),
        vec![0x01]
    );
    assert_eq!(
        sent(with(KeyCode::Char('c'), false, true, false)),
        vec![0x03]
    );
    assert_eq!(
        sent(with(KeyCode::Char('z'), false, true, false)),
        vec![0x1A]
    );
}

#[test]
fn ctrl_c_is_the_byte_that_reaches_a_windows_console() {
    assert_eq!(
        sent(with(KeyCode::Char('c'), false, true, false)),
        vec![0x03]
    );
}

#[test]
fn every_control_letter_is_the_consecutive_control_byte() {
    for (index, letter) in "abcdefghijklmnopqrstuvwxyz".chars().enumerate() {
        assert_eq!(
            sent(with(KeyCode::Char(letter), false, true, false)),
            vec![0x01 + index as u8],
            "Ctrl+{letter} is 0x{:02X}",
            0x01 + index as u8
        );
    }
}

#[test]
fn ctrl_plus_an_uppercase_letter_is_the_same_byte() {
    assert_eq!(
        sent(with(KeyCode::Char('C'), false, true, false)),
        vec![0x03]
    );
    assert_eq!(
        sent(with(KeyCode::Char('A'), false, true, false)),
        vec![0x01],
        "Shift+Ctrl+A has to interrupt exactly like Ctrl+A"
    );
}

#[test]
fn ctrl_plus_punctuation_is_the_classic_mapping() {
    for (char, byte) in [
        (' ', 0x00),
        ('@', 0x00),
        ('\\', 0x1C),
        (']', 0x1D),
        ('^', 0x1E),
        ('_', 0x1F),
    ] {
        assert_eq!(
            sent(with(KeyCode::Char(char), false, true, false)),
            vec![byte],
            "Ctrl+{char:?} is 0x{byte:02X}"
        );
    }
}

#[test]
fn ctrl_plus_the_bracket_is_escape() {
    assert_eq!(
        sent(with(KeyCode::Char('['), false, true, false)),
        vec![0x1B],
        "Ctrl+[ and the Escape key send the same byte; that is what a terminal does"
    );
}

#[test]
fn ctrl_plus_question_mark_is_delete() {
    assert_eq!(
        sent(with(KeyCode::Char('?'), false, true, false)),
        vec![0x7F],
        "Ctrl+? is DEL, not 0x1F and not `?`"
    );
}

// ----------------------------------------------------------------------- Alt

#[test]
fn alt_prefixes_escape_to_a_letter() {
    assert_eq!(
        sent(with(KeyCode::Char('x'), false, false, true)),
        seq("\x1bx"),
        "Alt+x is the Meta encoding; a GUI frontend must send it and not the accent \
         a desktop toolkit would put on screen"
    );
}

#[test]
fn alt_prefixes_escape_to_every_key_that_has_a_body() {
    assert_eq!(
        sent(with(KeyCode::Enter, false, false, true)),
        seq("\x1b\r")
    );
    assert_eq!(sent(with(KeyCode::Tab, false, false, true)), seq("\x1b\t"));
    assert_eq!(
        sent(with(KeyCode::Backspace, false, false, true)),
        seq("\x1b\x7f")
    );
    assert_eq!(
        sent(with(KeyCode::Escape, false, false, true)),
        seq("\x1b\x1b")
    );
    assert_eq!(
        sent(with(KeyCode::BackTab, true, false, true)),
        seq("\x1b\x1b[Z"),
        "the Meta prefix goes in front of the whole sequence, not inside it"
    );
}

#[test]
fn alt_on_a_cursor_key_becomes_the_modifier_parameter_not_a_prefix() {
    // Both would be read as "Alt+Up" by most programs, but only one of them is
    // what xterm sends; a prefix here would swallow the `A` as a literal.
    assert_eq!(
        sent(with(KeyCode::Up, false, false, true)),
        seq("\x1b[1;3A")
    );
    assert_eq!(
        sent(with(KeyCode::Home, false, false, true)),
        seq("\x1b[1;3H"),
        "the parameter form also applies to Home and End"
    );
}

#[test]
fn alt_gr_is_escape_then_the_control_byte() {
    // An AltGr keyboard sends Ctrl+Alt for one key. The shape is ESC then the
    // control byte, in that order.
    assert_eq!(
        sent(with(KeyCode::Char('@'), false, true, true)),
        seq("\x1b\x00"),
        "Ctrl+Alt+@ is ESC NUL"
    );
    assert_eq!(
        sent(with(KeyCode::Char('c'), false, true, true)),
        seq("\x1b\x03")
    );
}

#[test]
fn alt_plus_an_unencodable_control_combo_is_none() {
    // ESC ESC 0x03 would be read by the shell as two keys pressed at once.
    assert_eq!(
        encode(with(KeyCode::Char('1'), false, true, true)),
        None,
        "there is no AltGr encoding for a character Ctrl cannot encode"
    );
}

// ----------------------------------------------------------------- the rest

#[test]
fn a_control_character_is_never_sent_as_a_character() {
    // A `Char('\n')` reaching here means a frontend handed over an untranslated
    // key; sending LF on top of the CR that Enter already sends is a double line
    // feed.
    for c in ['\n', '\r', '\t', '\u{00}', '\u{1B}', '\u{7F}', '\u{009B}'] {
        assert_eq!(
            encode(plain(KeyCode::Char(c))),
            None,
            "{c:?} is a control byte, not something a keyboard presses"
        );
    }
}

#[test]
fn ctrl_plus_a_character_without_a_classic_byte_is_none() {
    for c in ['1', '-', ';', '\'', ',', '.', '/', '\u{00F6}', '\u{65E5}'] {
        assert_eq!(
            encode(with(KeyCode::Char(c), false, true, false)),
            None,
            "Ctrl+{c:?} has no defined byte; the encoder says so instead of guessing"
        );
    }
}

#[test]
fn a_function_key_outside_f1_to_f12_is_none() {
    assert_eq!(encode(plain(KeyCode::F(0))), None, "F0 is not a key");
    assert_eq!(
        encode(plain(KeyCode::F(13))),
        None,
        "F13 exists on some keyboards and is out of this table"
    );
    assert_eq!(encode(plain(KeyCode::F(255))), None);
}

#[test]
fn none_is_never_an_empty_vec() {
    // An `Option` that answered "empty" would make a frontend send nothing and
    // look like a dropped key rather than like an unsupported one.
    for key in [
        plain(KeyCode::F(13)),
        with(KeyCode::Char('1'), false, true, false),
        with(KeyCode::Enter, false, true, false),
    ] {
        assert_eq!(encode(key), None);
    }
}

#[test]
fn ctrl_on_a_key_that_carries_no_modifier_is_none() {
    // Enter, Tab, Backspace, Escape and BackTab have no Ctrl form in this table.
    // Sending the unmodified byte would claim "the user pressed Enter" when they
    // pressed Ctrl+Enter, which is a lie the shell acts on.
    for code in [
        KeyCode::Enter,
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Backspace,
        KeyCode::Escape,
    ] {
        assert_eq!(
            encode(with(code, false, true, false)),
            None,
            "{code:?} has no Ctrl encoding here"
        );
    }
}

// ------------------------------------------------------ `encode_char` itself

#[test]
fn encode_char_agrees_with_encode_for_a_character_key() {
    for (c, ctrl, alt) in [
        ('a', false, false),
        ('a', true, false),
        ('a', false, true),
        ('[', true, false),
        ('@', true, true),
        ('\u{00E4}', false, false),
    ] {
        assert_eq!(
            encode_char(c, ctrl, alt),
            encode(with(KeyCode::Char(c), false, ctrl, alt)),
            "the two entry points must not be able to disagree for {c:?}"
        );
    }
}

#[test]
fn encode_char_refuses_what_encode_refuses() {
    assert_eq!(encode_char('\n', false, false), None);
    assert_eq!(encode_char('1', true, false), None);
    assert_eq!(encode_char('1', true, true), None);
    assert_eq!(encode_char('z', true, true), Some(seq("\x1b\x1a")));
}

// -------------------------------------------------------- `is_control_byte`

#[test]
fn is_control_byte_is_true_for_the_letter_control_bytes() {
    for b in 0x01..=0x1A {
        assert!(is_control_byte(b), "0x{b:02X} is a Ctrl+letter byte");
    }
}

#[test]
fn is_control_byte_is_true_for_delete() {
    assert!(is_control_byte(0x7F));
}

#[test]
fn is_control_byte_is_false_outside_the_c0_letter_range() {
    // NUL is Ctrl+Space and not a letter, ESC is the Escape key, 0x1C..0x1F are
    // Ctrl+\ ] ^ _: the predicate answers "did a letter key become a control
    // byte", not "is this a C0 byte".
    for b in [
        0x00, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x20, 0x41, 0x7E, 0x80, 0xFF,
    ] {
        assert!(
            !is_control_byte(b),
            "0x{b:02X} is not a letter control byte"
        );
    }
}

#[test]
fn every_control_letter_encoding_is_recognised_by_the_predicate() {
    for letter in "abcdefghijklmnopqrstuvwxyz".chars() {
        let bytes = sent(with(KeyCode::Char(letter), false, true, false));
        assert_eq!(bytes.len(), 1, "Ctrl+{letter} is one byte");
        assert!(
            is_control_byte(bytes[0]),
            "the bytes encode() returns for Ctrl+{letter} must be a control byte"
        );
    }
}

#[test]
fn application_cursor_mode_uses_ss3_for_plain_arrows() {
    for (code, suffix) in [
        (KeyCode::Up, b'A'),
        (KeyCode::Down, b'B'),
        (KeyCode::Right, b'C'),
        (KeyCode::Left, b'D'),
    ] {
        assert_eq!(
            keys::encode_with_cursor_mode(plain(code), true),
            Some(vec![0x1b, b'O', suffix]),
        );
        assert_eq!(
            keys::encode_with_cursor_mode(plain(code), false),
            encode(plain(code))
        );
    }
    assert_eq!(
        keys::encode_with_cursor_mode(with(KeyCode::Up, false, true, false), true),
        encode(with(KeyCode::Up, false, true, false)),
        "modified arrows retain their xterm sequence"
    );
}

/// Home and End follow the cursor-key mode as xterm does: `SS3 H` / `SS3 F`
/// when an application (vim, less, htop) has turned DECCKM on. Vim's terminfo
/// entry (`khome=\EOH`) knows only that form; `CSI H` reached it as a lone ESC
/// and left Insert mode.
#[test]
fn application_cursor_mode_uses_ss3_for_plain_home_and_end() {
    for (code, suffix) in [(KeyCode::Home, b'H'), (KeyCode::End, b'F')] {
        assert_eq!(
            keys::encode_with_cursor_mode(plain(code), true),
            Some(vec![0x1b, b'O', suffix]),
        );
        assert_eq!(
            keys::encode_with_cursor_mode(plain(code), false),
            Some(vec![0x1b, b'[', suffix]),
        );
    }
    assert_eq!(
        keys::encode_with_cursor_mode(with(KeyCode::Home, false, true, false), true),
        encode(with(KeyCode::Home, false, true, false)),
        "modified Home keeps its xterm CSI form"
    );
}

/// A key by its name is the key the keyboard would press, and a name that is
/// not in the table is nothing.
#[test]
fn a_name_says_the_key_the_keyboard_would_press() {
    let bytes = |name: &str| Key::from_name(name).and_then(encode);
    for (name, expected) in [
        ("enter", &b"\r"[..]),
        ("Ctrl+C", b"\x03"),
        ("up", b"\x1b[A"),
        ("shift+tab", b"\x1b[Z"),
        ("ctrl+left", b"\x1b[1;5D"),
        ("f10", b"\x1b[21~"),
        ("alt+x", b"\x1bx"),
        ("ctrl+space", b"\x00"),
    ] {
        assert_eq!(bytes(name).as_deref(), Some(expected), "{name}");
    }
    for name in [
        "",
        "a",
        "hello",
        "f13",
        "ctrl+enter",
        "ctrl+ctrl+c",
        "ctrl+",
        "menu",
    ] {
        assert_eq!(bytes(name), None, "{name}");
    }
}
