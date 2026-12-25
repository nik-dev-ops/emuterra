//! The mouse report encoder.
//!
//! ## What this file is for
//!
//! One table, one row per (tracking × encoding × event), and the bytes of
//! each row written out by hand. The oracle is xterm: its `ctlseqs` document
//! for the protocol and its `button.c` for the arithmetic. Every expected
//! byte string here was derived from those two, not from the encoder — a
//! table built from the encoder proves nothing.
//!
//! The claims this file carries, each with its own test:
//!
//! 1. **The bytes of every encoding.** X10, `1005`, `1006`, `1015` and
//!    `1016`.
//! 2. **The tracking modes decide what is reported at all.** Mode `9` asks
//!    for presses only, mode `1000` for presses and releases, mode `1002` for
//!    presses, releases and drags, mode `1003` for every motion.
//! 3. **The encoding precedence is xterm's**: `1016` beats `1006` beats
//!    `1015` beats `1005` beats the X10 encoding.
//! 4. **A coordinate the encoding cannot hold is not reported** — never a
//!    wrapped byte that lands the click in the wrong place.
//!
//! ## The mutation
//!
//! *Drop the `+32` bias for X10*. The mutation is in
//! `the_x10_encoding_carries_the_plus_32_bias`, which is the **first** row of
//! the table, and dropping the bias makes it red.

use emuterra_termcore::{
    encode_mouse, Modes, MouseButton, MouseEncoding, MouseEvent, MouseEventKind, MouseModifiers,
    MouseTracking, UTF8_MAX_COORDINATE, X10_MAX_COORDINATE,
};

/// The encodings a row is encoded under.
const NONE: &[MouseEncoding] = &[];
const SGR: &[MouseEncoding] = &[MouseEncoding::SGR];
const UTF8: &[MouseEncoding] = &[MouseEncoding::UTF8];
const URXVT: &[MouseEncoding] = &[MouseEncoding::URXVT];
const PIXEL: &[MouseEncoding] = &[MouseEncoding::SGR_PIXEL];

/// The modes a row is encoded under.
fn modes(tracking: MouseTracking, encodings: &[MouseEncoding]) -> Modes {
    let mut encoding = MouseEncoding::NONE;
    for one in encodings {
        encoding = encoding.with(*one);
    }
    Modes {
        mouse_tracking: tracking,
        mouse_encoding: encoding,
        ..Modes::default()
    }
}

/// A press of the left button at column 10, row 5.
fn press_left() -> MouseEvent {
    MouseEvent::press(MouseButton::Left, 10, 5)
}

/// One row of the table.
struct Row {
    /// What the row is about — the name is in the failure message.
    name: &'static str,
    /// The tracking mode.
    tracking: MouseTracking,
    /// The encodings the program asked for.
    encodings: &'static [MouseEncoding],
    /// The event.
    event: MouseEvent,
    /// The bytes, or `None` when the event is **not reported**.
    expected: Option<&'static [u8]>,
}

/// The table: one row per (tracking × encoding × event).
fn rows() -> Vec<Row> {
    let shift = MouseModifiers {
        shift: true,
        ..MouseModifiers::default()
    };
    let meta = MouseModifiers {
        meta: true,
        ..MouseModifiers::default()
    };
    let ctrl = MouseModifiers {
        ctrl: true,
        ..MouseModifiers::default()
    };

    vec![
        // ---- the X10 encoding, the one every terminal speaks ----
        Row {
            name: "X10: a press is ESC [ M Cb Cx Cy, with the +32 bias on all three",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: press_left(),
            expected: Some(b"\x1b[M *%"),
        },
        Row {
            name: "X10: a release is the code 35",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: MouseEvent::release(MouseButton::Left, 10, 5),
            expected: Some(b"\x1b[M#*%"),
        },
        Row {
            name: "X10: shift adds 4",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: press_left().with_mods(shift),
            expected: Some(b"\x1b[M$*%"),
        },
        Row {
            name: "X10: meta adds 8",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: press_left().with_mods(meta),
            expected: Some(b"\x1b[M(*%"),
        },
        Row {
            name: "X10: control adds 16",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: press_left().with_mods(ctrl),
            expected: Some(b"\x1b[M0*%"),
        },
        Row {
            name: "X10: the middle button is the code 33",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: MouseEvent::press(MouseButton::Middle, 10, 5),
            expected: Some(b"\x1b[M!*%"),
        },
        Row {
            name: "X10: the right button is the code 34",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: MouseEvent::press(MouseButton::Right, 10, 5),
            expected: Some(b"\x1b[M\"*%"),
        },
        // ---- mode 9: presses only ----
        Row {
            name: "mode 9: a press is reported",
            tracking: MouseTracking::X10,
            encodings: NONE,
            event: press_left(),
            expected: Some(b"\x1b[M *%"),
        },
        Row {
            name: "mode 9: a release is not reported",
            tracking: MouseTracking::X10,
            encodings: NONE,
            event: MouseEvent::release(MouseButton::Left, 10, 5),
            expected: None,
        },
        Row {
            name: "mode 9: a motion is not reported",
            tracking: MouseTracking::X10,
            encodings: NONE,
            event: MouseEvent::motion(Some(MouseButton::Left), 10, 5),
            expected: None,
        },
        Row {
            name: "mode 9: the wheel is not reported",
            tracking: MouseTracking::X10,
            encodings: NONE,
            event: MouseEvent::wheel(MouseButton::WheelUp, 10, 5),
            expected: None,
        },
        Row {
            name: "mode 9: the modifiers are not in the code",
            tracking: MouseTracking::X10,
            encodings: NONE,
            event: press_left().with_mods(shift),
            expected: Some(b"\x1b[M *%"),
        },
        // ---- mode 1000: no motion ----
        Row {
            name: "mode 1000: a drag is not reported",
            tracking: MouseTracking::Normal,
            encodings: NONE,
            event: MouseEvent::motion(Some(MouseButton::Left), 10, 5),
            expected: None,
        },
        // ---- mode 1002: drags, but not a bare motion ----
        Row {
            name: "mode 1002: a drag is reported",
            tracking: MouseTracking::Button,
            encodings: SGR,
            event: MouseEvent::motion(Some(MouseButton::Left), 10, 5),
            expected: Some(b"\x1b[<32;10;5M"),
        },
        Row {
            name: "mode 1002: a bare motion is not reported",
            tracking: MouseTracking::Button,
            encodings: SGR,
            event: MouseEvent::motion(None, 10, 5),
            expected: None,
        },
        // ---- mode 1003: every motion ----
        Row {
            name: "mode 1003: a bare motion is reported",
            tracking: MouseTracking::Any,
            encodings: SGR,
            event: MouseEvent::motion(None, 10, 5),
            expected: Some(b"\x1b[<35;10;5M"),
        },
        Row {
            name: "mode 1003: a drag is reported",
            tracking: MouseTracking::Any,
            encodings: SGR,
            event: MouseEvent::motion(Some(MouseButton::Left), 10, 5),
            expected: Some(b"\x1b[<32;10;5M"),
        },
        // ---- the wheel ----
        Row {
            name: "the wheel up is 64 in SGR",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::wheel(MouseButton::WheelUp, 10, 5),
            expected: Some(b"\x1b[<64;10;5M"),
        },
        Row {
            name: "the wheel down is 65 in SGR",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::wheel(MouseButton::WheelDown, 10, 5),
            expected: Some(b"\x1b[<65;10;5M"),
        },
        Row {
            name: "the wheel left is 66 in SGR",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::wheel(MouseButton::WheelLeft, 10, 5),
            expected: Some(b"\x1b[<66;10;5M"),
        },
        Row {
            name: "the wheel right is 67 in SGR",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::wheel(MouseButton::WheelRight, 10, 5),
            expected: Some(b"\x1b[<67;10;5M"),
        },
        Row {
            name: "the wheel's release is not reported",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::release(MouseButton::WheelUp, 10, 5),
            expected: None,
        },
        // ---- 1005: UTF-8 coordinates ----
        Row {
            name: "1005: a small coordinate is the same byte as X10's",
            tracking: MouseTracking::Normal,
            encodings: UTF8,
            event: press_left(),
            expected: Some(b"\x1b[M *%"),
        },
        Row {
            name: "1005: a coordinate above 95 takes two bytes",
            tracking: MouseTracking::Normal,
            encodings: UTF8,
            event: MouseEvent::press(MouseButton::Left, 100, 5),
            expected: Some(b"\x1b[M \xc2\x84%"),
        },
        Row {
            name: "1005: the largest coordinate the encoding can carry is written",
            tracking: MouseTracking::Normal,
            encodings: UTF8,
            event: MouseEvent::press(MouseButton::Left, UTF8_MAX_COORDINATE, 5),
            expected: Some(b"\x1b[M \xdf\xbf%"),
        },
        Row {
            name: "1005: a coordinate past the ceiling is not reported",
            tracking: MouseTracking::Normal,
            encodings: UTF8,
            event: MouseEvent::press(MouseButton::Left, UTF8_MAX_COORDINATE + 1, 5),
            expected: None,
        },
        // ---- 1006: SGR ----
        Row {
            name: "1006: a press is ESC [ < b ; x ; y M",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: press_left(),
            expected: Some(b"\x1b[<0;10;5M"),
        },
        Row {
            name: "1006: a release ends with an m and keeps the button",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::release(MouseButton::Left, 10, 5),
            expected: Some(b"\x1b[<0;10;5m"),
        },
        Row {
            name: "1006: a release of the middle button keeps the middle button",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::release(MouseButton::Middle, 10, 5),
            expected: Some(b"\x1b[<1;10;5m"),
        },
        Row {
            name: "1006: shift adds 4",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: press_left().with_mods(shift),
            expected: Some(b"\x1b[<4;10;5M"),
        },
        Row {
            name: "1006: meta adds 8",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: press_left().with_mods(meta),
            expected: Some(b"\x1b[<8;10;5M"),
        },
        Row {
            name: "1006: control adds 16",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: press_left().with_mods(ctrl),
            expected: Some(b"\x1b[<16;10;5M"),
        },
        Row {
            name: "1006: there is no coordinate ceiling",
            tracking: MouseTracking::Normal,
            encodings: SGR,
            event: MouseEvent::press(MouseButton::Left, 5000, 5),
            expected: Some(b"\x1b[<0;5000;5M"),
        },
        // ---- 1015: urxvt ----
        Row {
            name: "1015: the button carries the X10 encoding as a decimal",
            tracking: MouseTracking::Normal,
            encodings: URXVT,
            event: press_left(),
            expected: Some(b"\x1b[32;10;5M"),
        },
        Row {
            name: "1015: a release is the code 35",
            tracking: MouseTracking::Normal,
            encodings: URXVT,
            event: MouseEvent::release(MouseButton::Left, 10, 5),
            expected: Some(b"\x1b[35;10;5M"),
        },
        Row {
            name: "1015: shift adds 4 to the code",
            tracking: MouseTracking::Normal,
            encodings: URXVT,
            event: press_left().with_mods(shift),
            expected: Some(b"\x1b[36;10;5M"),
        },
        Row {
            name: "1015: there is no coordinate ceiling",
            tracking: MouseTracking::Normal,
            encodings: URXVT,
            event: MouseEvent::press(MouseButton::Left, 5000, 5),
            expected: Some(b"\x1b[32;5000;5M"),
        },
        // ---- 1016: SGR in pixels ----
        Row {
            name: "1016: the position is the pixel, one-based",
            tracking: MouseTracking::Normal,
            encodings: PIXEL,
            event: press_left().with_pixels((100, 50)),
            expected: Some(b"\x1b[<0;101;51M"),
        },
        Row {
            name: "1016: without a pixel position there is nothing to report",
            tracking: MouseTracking::Normal,
            encodings: PIXEL,
            event: press_left(),
            expected: None,
        },
        // ---- the mouse is off ----
        Row {
            name: "the mouse off reports nothing",
            tracking: MouseTracking::Off,
            encodings: SGR,
            event: press_left(),
            expected: None,
        },
    ]
}

/// Every row of the table.
#[test]
fn every_row_of_the_table_is_the_bytes_xterm_writes() {
    for row in rows() {
        let modes = modes(row.tracking, row.encodings);
        let got = encode_mouse(&row.event, &modes);
        match (row.expected, got) {
            (Some(expected), Some(got)) => assert_eq!(
                got,
                expected,
                "row: {}\n  got:      {:?}\n  expected: {:?}",
                row.name,
                String::from_utf8_lossy(&got),
                String::from_utf8_lossy(expected)
            ),
            (None, None) => {}
            (expected, got) => panic!(
                "row: {}\n  got:      {:?}\n  expected: {:?}",
                row.name,
                got.map(|b| String::from_utf8_lossy(&b).into_owned()),
                expected.map(|b| String::from_utf8_lossy(b).into_owned())
            ),
        }
    }
}

/// The table is not empty, and its first row is the X10 press.
///
/// Dropping the X10 coordinate's `+32` bias has to make **this** row fail — a
/// table whose first row were something else would let that through.
#[test]
fn the_first_row_of_the_table_is_the_x10_press() {
    let first = &rows()[0];
    assert_eq!(first.tracking, MouseTracking::Normal);
    assert!(
        first.encodings.is_empty(),
        "the first row is the X10 encoding"
    );
    assert_eq!(first.event.kind, MouseEventKind::Press);
    assert_eq!(first.expected, Some(&b"\x1b[M *%"[..]));
}

/// The `+32` bias is on every number of the X10 encoding.
#[test]
fn the_x10_encoding_carries_the_plus_32_bias() {
    let modes = modes(MouseTracking::Normal, &[]);
    let got = encode_mouse(&press_left(), &modes).expect("a press is reported");
    assert_eq!(
        got, b"\x1b[M *%",
        "the X10 encoding writes the button and the two coordinates with the +32 bias"
    );
    assert_eq!(got[3], 32, "the button's code is the button plus 32");
    assert_eq!(got[4], 10 + 32, "the column is the column plus 32");
    assert_eq!(got[5], 5 + 32, "the row is the row plus 32");
}

/// The X10 encoding refuses a coordinate it cannot carry.
///
/// Xterm clamps the coordinate to 223 and writes a `0` byte, which a program
/// reads as column 0 — a click in the wrong place. **the event is not
/// reported**.
#[test]
fn x10_refuses_a_coordinate_it_cannot_encode() {
    let modes = modes(MouseTracking::Normal, &[]);

    let at_the_ceiling = MouseEvent::press(MouseButton::Left, X10_MAX_COORDINATE, 5);
    let report =
        encode_mouse(&at_the_ceiling, &modes).expect("223 is the last column X10 can carry");
    assert_eq!(report[4], 255, "the last column is written as 255");

    let past_the_ceiling = MouseEvent::press(MouseButton::Left, X10_MAX_COORDINATE + 1, 5);
    assert_eq!(
        encode_mouse(&past_the_ceiling, &modes),
        None,
        "a column past 223 must not be reported — never a wrapped byte"
    );

    let past_the_ceiling_row = MouseEvent::press(MouseButton::Left, 5, X10_MAX_COORDINATE + 1);
    assert_eq!(
        encode_mouse(&past_the_ceiling_row, &modes),
        None,
        "a row past 223 must not be reported either"
    );
}

/// The encoding precedence is xterm's.
#[test]
fn the_encoding_precedence_is_xterms() {
    // 1016 beats 1006.
    let both = modes(
        MouseTracking::Normal,
        &[MouseEncoding::SGR_PIXEL, MouseEncoding::SGR],
    );
    let report = encode_mouse(&press_left().with_pixels((7, 9)), &both).expect("reported");
    assert_eq!(
        report, b"\x1b[<0;8;10M",
        "1016 wins over 1006, and the position is the pixel"
    );

    // 1006 beats 1015 and 1005.
    let three = modes(
        MouseTracking::Normal,
        &[
            MouseEncoding::SGR,
            MouseEncoding::URXVT,
            MouseEncoding::UTF8,
        ],
    );
    assert_eq!(
        encode_mouse(&press_left(), &three),
        Some(b"\x1b[<0;10;5M".to_vec()),
        "1006 wins over 1015 and 1005"
    );

    // 1015 beats 1005.
    let two = modes(
        MouseTracking::Normal,
        &[MouseEncoding::URXVT, MouseEncoding::UTF8],
    );
    assert_eq!(
        encode_mouse(&press_left(), &two),
        Some(b"\x1b[32;10;5M".to_vec()),
        "1015 wins over 1005"
    );

    // 1005 beats the X10 encoding.
    let one = modes(MouseTracking::Normal, &[MouseEncoding::UTF8]);
    assert_eq!(
        encode_mouse(&press_left(), &one),
        Some(b"\x1b[M *%".to_vec()),
        "1005 is the encoding when nothing better was asked for"
    );

    // With nothing asked for, the X10 encoding.
    let none = modes(MouseTracking::Normal, &[]);
    assert_eq!(
        encode_mouse(&press_left(), &none),
        Some(b"\x1b[M *%".to_vec()),
        "the X10 encoding is the one every terminal speaks"
    );
}

/// The wheel's button is `64` in SGR and `96` in the X10 family.
///
/// The two differ by the `+32` bias the X10 family carries and the SGR
/// family does not, and the difference is the kind of thing that is written
/// down once and then believed.
#[test]
fn the_wheel_button_is_64_in_sgr_and_96_in_the_x10_family() {
    let wheel = MouseEvent::wheel(MouseButton::WheelUp, 10, 5);

    let sgr = modes(MouseTracking::Normal, &[MouseEncoding::SGR]);
    assert_eq!(
        encode_mouse(&wheel, &sgr),
        Some(b"\x1b[<64;10;5M".to_vec()),
        "the SGR family's button value starts at zero"
    );

    let x10 = modes(MouseTracking::Normal, &[]);
    assert_eq!(
        encode_mouse(&wheel, &x10),
        Some(b"\x1b[M`*%".to_vec()),
        "the X10 family's button value carries the +32 bias"
    );
}

/// A button the encoding cannot carry is not reported.
#[test]
fn a_button_the_encoding_cannot_carry_is_not_reported() {
    // Mode 9 carries buttons 1 to 3 only.
    let mode_nine = modes(MouseTracking::X10, &[]);
    assert_eq!(
        encode_mouse(&MouseEvent::press(MouseButton::WheelUp, 10, 5), &mode_nine),
        None,
        "mode 9 cannot carry the wheel"
    );

    // The X10 family carries up to button 11.
    let x10 = modes(MouseTracking::Normal, &[]);
    assert_eq!(
        encode_mouse(&MouseEvent::press(MouseButton::Other(11), 10, 5), &x10),
        Some(b"\x1b[M\xa3*%".to_vec()),
        "button 11 is the last one the X10 family carries"
    );
    assert_eq!(
        encode_mouse(&MouseEvent::press(MouseButton::Other(12), 10, 5), &x10),
        None,
        "button 12 is past what the X10 family carries"
    );
}

/// The encoder is pure: the same event and the same modes give the same bytes.
#[test]
fn the_encoder_is_pure() {
    let modes = modes(MouseTracking::Normal, &[MouseEncoding::SGR]);
    let event = press_left().with_mods(MouseModifiers {
        ctrl: true,
        ..MouseModifiers::default()
    });
    let first = encode_mouse(&event, &modes);
    let second = encode_mouse(&event, &modes);
    assert_eq!(first, second);
    assert_eq!(first, Some(b"\x1b[<16;10;5M".to_vec()));
}
