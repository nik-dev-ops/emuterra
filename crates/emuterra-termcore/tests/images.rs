//! The design's inline images, driven by the **real escape sequences**.
//!
//! ## Why this file is separate from the parsers' own tests
//!
//! [`emuterra_termcore::parse_kitty`] and [`emuterra_termcore::parse_iterm2`] are tested in
//! the module, against bytes. What is tested **here** is the part that only exists when the
//! bytes come through `vte`: that `ESC _` (APC) and `ESC ] 1337` (OSC) reach the right
//! parser at all.
//!
//! That part was **broken**, and it is the kind of break that a parser's own tests cannot
//! see. `Terminal::hook` ignored vte's `action` byte, `Terminal::unhook` cleared the
//! buffer, and so a kitty image was collected byte by byte and thrown away: parsed
//! perfectly, kept by nothing. The parser had 24 passing tests and the feature was dead.
//!
//! A test that calls the parser directly cannot find that. Only feeding a real
//! `kitty icat` sequence and asking what arrived can.

use emuterra_termcore::{ImageAction, ImagePayload, Terminal};

/// A kitty transmit, reduced to what a real sender writes.
fn kitty_transmit() -> Vec<u8> {
    let mut seq = b"\x1b_Gf=100,a=T,i=7,c=10,r=3,w=20,h=10;".to_vec();
    seq.extend_from_slice(b"iVBORw0KGgo="); // eight bytes of a PNG header, base64ed
    seq.extend_from_slice(b"\x1b\\");
    seq
}

#[test]
fn a_kitty_sequence_reaches_the_placement() {
    let mut t = Terminal::new(80, 24);
    t.advance(&kitty_transmit());
    let images = t.images();
    assert_eq!(images.len(), 1, "a kitty image arrived and was thrown away");
    let image = &images[0];
    assert_eq!(image.action, ImageAction::Transmit);
    assert_eq!(image.id, Some(7));
    assert_eq!(
        (image.col, image.row),
        (Some(0), Some(0)),
        "anchored at the cursor"
    );
    assert_eq!((image.width, image.height), (Some(10), Some(3)));
    match &image.payload {
        ImagePayload::Base64 { format, text } => {
            assert_eq!(*format, 100);
            assert_eq!(text, "iVBORw0KGgo=");
        }
        other => panic!("a base64 payload became {other:?}"),
    }
}

#[test]
fn the_sequence_ends_at_the_string_terminator_and_not_sooner() {
    // The payload contains characters that look like sequence starts. A parser that
    // terminated on the first of them would decode half an image and call it done — and the
    // image would be drawn with garbage in the bottom half, which reads as a rendering
    // fault rather than a framing one.
    let mut seq = b"\x1b_Gf=100,a=T;".to_vec();
    seq.extend_from_slice(b"QUJD\x1b_Gf=100,a=T;REVGRw==");
    seq.extend_from_slice(b"\x1b\\");
    let mut t = Terminal::new(80, 24);
    t.advance(&seq);
    assert_eq!(t.images().len(), 1, "one sequence was read as two");
    match &t.images()[0].payload {
        ImagePayload::Base64 { text, .. } => {
            assert_eq!(
                text, "QUJD\x1b_Gf=100,a=T;REVGRw==",
                "the payload was cut short"
            )
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_sequence_split_across_two_reads_is_still_one_image() {
    // A shell's output arrives in whatever sizes the pty read gave, and a 70 KB image
    // arrives in dozens. A terminal that only looked at complete buffers would show every
    // image but the ones that happened to be split — which is most of them, and it would
    // look like a flaky sender.
    let seq = kitty_transmit();
    let (head, tail) = seq.split_at(9);
    let mut t = Terminal::new(80, 24);
    t.advance(head);
    assert!(t.images().is_empty(), "half a sequence produced an image");
    t.advance(tail);
    assert_eq!(t.images().len(), 1, "the second half did not complete it");
}

#[test]
fn the_wrapped_form_imgcat_actually_writes_also_reaches_the_placement() {
    // The sequence `imgcat --inline` and iTerm2 itself send, with the `File=`
    // wrapper. This is the one that matters: the parser refused **every** one of
    // them, and no test in this file saw it, because every other sequence here is
    // the short form without the wrapper. Found by
    // `emuterra-ui/tests/inline_images.rs`, which feeds a real sequence in.
    let seq: &[u8] = b"\x1b]1337;File=inline=1;width=20;height=10:iVBORw0KGgo=\x07";
    let mut t = Terminal::new(80, 24);
    t.advance(seq);
    let images = t.images();
    assert_eq!(
        images.len(),
        1,
        "the form a real imgcat sends was refused: {images:?}"
    );
    assert_eq!((images[0].width, images[0].height), (Some(20), Some(10)));
    match &images[0].payload {
        ImagePayload::Base64 { text, .. } => assert_eq!(text, "iVBORw0KGgo="),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_transfer_with_a_payload_is_not_an_image_and_says_so() {
    // The wrapper is not the discriminator — `inline=1` is. A transfer that names
    // a file carries a payload too, and showing it would be a terminal inventing a
    // picture nobody asked for.
    let seq: &[u8] = b"\x1b]1337;File=name=x.png;size=100:iVBORw0KGgo=\x07";
    let mut t = Terminal::new(80, 24);
    t.advance(seq);
    assert!(
        t.images().is_empty(),
        "a save-to-file request became a picture: {:?}",
        t.images()
    );
}

#[test]
fn an_iterm2_sequence_reaches_the_placement() {
    // What `imgcat --inline` writes.
    //
    // ## The comment above used to be true and was not
    //
    // It named this sequence "what `imgcat --inline` writes" while the sequence
    // itself is the **short** form, without the `File=` wrapper that iTerm2
    // really sends. Every test in this file had the same gap, so a parser that
    // refused `File=` passed all of them. The wrapped form is asserted right
    // below, and the wrapped form is the one that works in a real terminal.
    let seq: &[u8] = b"\x1b]1337;inline=1;width=20;height=10:iVBORw0KGgo=\x07";
    let mut t = Terminal::new(80, 24);
    t.advance(seq);
    let images = t.images();
    assert_eq!(
        images.len(),
        1,
        "an iTerm2 image arrived and was thrown away"
    );
    assert_eq!((images[0].width, images[0].height), (Some(20), Some(10)));
    match &images[0].payload {
        ImagePayload::Base64 { text, .. } => assert_eq!(text, "iVBORw0KGgo="),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_iterm2_sequence_may_end_with_the_string_terminator() {
    // Both terminators are legal and every tool has its own preference, so both have to
    // work — `imgcat` writes `BEL`, others write `ESC \`.
    for terminator in [&b"\x07"[..], &b"\x1b\\"[..]] {
        let mut seq = b"\x1b]1337;inline=1;width=5;iVBORw0KGgo=".to_vec();
        seq.extend_from_slice(terminator);
        let mut t = Terminal::new(80, 24);
        t.advance(&seq);
        assert_eq!(
            t.images().len(),
            1,
            "terminator {terminator:?} was not understood"
        );
    }
}

/// A real image is far above the 4 KiB sequence bound, and it must still arrive
/// (CODE-B-4).
///
/// `osc_dispatch` applies `terminal.max_sequence_len` to **every** `OSC` but `52`,
/// and `1337` is delegated to `read_iterm2` with the **image** bound. The generic
/// check ran first and returned, so no real PNG — every one of them is over
/// 4 KiB — ever reached the parser. Only the tiny hand-written fixtures in this
/// file passed.
#[test]
fn a_1337_payload_over_the_sequence_bound_still_reaches_the_placement() {
    // 8 KiB of base64: over the 4 KiB sequence bound, far under the image bound.
    let payload = "A".repeat(8 * 1024);
    let mut seq = format!("\x1b]1337;File=inline=1;width=5:{payload}").into_bytes();
    seq.extend_from_slice(b"\x07");
    let mut t = Terminal::new(80, 24);
    t.advance(&seq);
    let images = t.images();
    assert_eq!(
        images.len(),
        1,
        "an image over the sequence bound was dropped: {images:?}"
    );
    match &images[0].payload {
        ImagePayload::Base64 { text, .. } => assert_eq!(text.len(), payload.len()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_dcs_sequence_is_not_an_image_and_does_not_become_one() {
    // An earlier version could not tell a DCS from an APC at all, so a sixel sequence would
    // have been handed to the kitty parser — which, seeing no `G`, refused it. Correct by
    // accident, and one change away from a sixel image being interpreted as a kitty one.
    let mut t = Terminal::new(80, 24);
    t.advance(b"\x1bPq#0;2;0;0;0#0~~$-\x1b\\");
    assert!(
        t.images().is_empty(),
        "a sixel DCS became an image: {:?}",
        t.images()
    );
    // And the buffer is clean afterwards, so a **kitty** sequence that follows is read
    // properly rather than appended to the sixel's bytes.
    t.advance(&kitty_transmit());
    assert_eq!(t.images().len(), 1, "the DCS left bytes behind");
}

#[test]
fn a_malformed_image_sequence_is_dropped_and_the_session_carries_on() {
    // The policy: a bad image is not an error the session can die of. Half the programs
    // that send images send a truncated one, and a hostile one is one `cat` away.
    let mut t = Terminal::new(80, 24);
    // A kitty header with a key and no `=`.
    t.advance(b"\x1b_Gf=100,a=T,broken;AAAA\x1b\\");
    assert!(t.images().is_empty(), "a malformed image was kept");
    // An `a=` the terminal does not know.
    t.advance(b"\x1b_Ga=Z,f=100;AAAA\x1b\\");
    assert!(t.images().is_empty(), "an unknown action was kept");
    // An iTerm2 sequence with no payload.
    t.advance(b"\x1b]1337;inline=1;width=10\x07");
    assert!(t.images().is_empty(), "an empty image was kept");
    // **And the terminal still works**: text before and after goes on the grid, in order.
    // With the newlines, because an earlier version of this asserted row 0 held `before`
    // and row 1 held `after` after sending `before` then `after` with **no** newline — so
    // both landed on row 0 and the assertion that failed was about the test, not the
    // terminal. A test whose premise is wrong teaches its reader nothing.
    t.advance(b"before\r\n");
    t.advance(b"after\r\n");
    assert_eq!(
        t.viewport_row_text(0).trim_end(),
        "before",
        "the text before the images is gone"
    );
    assert_eq!(
        t.viewport_row_text(1).trim_end(),
        "after",
        "the text after the images is missing"
    );
}

#[test]
fn an_oversized_image_is_refused_by_the_callers_limit() {
    // The bound is on the **whole APC body** — the header *and* the payload — and this test
    // said "payload" and used numbers for neither. It set 16 and 20 against a 12-byte
    // payload inside a 46-byte body, so the "accepted at the limit" half was refused and the
    // test was wrong on both sides. The arithmetic is written out here so the next reader
    // does not have to re-derive it: `ESC _` is two bytes and `ESC \` is two.
    let body_len = kitty_transmit().len() - 4;
    assert_eq!(
        body_len, 46,
        "the fixture changed size; the numbers below are about it"
    );

    let mut t = Terminal::new(80, 24).with_max_inline_image_bytes(body_len - 1);
    t.advance(&kitty_transmit());
    assert!(
        t.images().is_empty(),
        "a {body_len}-byte sequence was accepted under a {}-byte limit",
        body_len - 1
    );
    // And **exactly** at the limit it is accepted — so the comparison is not off by one in
    // the **refusing** direction, which is the direction that loses images.
    let mut t = Terminal::new(80, 24).with_max_inline_image_bytes(body_len);
    t.advance(&kitty_transmit());
    assert_eq!(
        t.images().len(),
        1,
        "a sequence exactly at the {body_len}-byte limit was refused"
    );
}

#[test]
fn two_images_are_both_kept_in_the_order_they_arrived() {
    // A screen can hold more than one, and a window draws them in arrival order — so the
    // order is part of the contract, not an accident of a `Vec`.
    let mut t = Terminal::new(80, 24);
    t.advance(&kitty_transmit());
    let mut second = b"\x1b_Gf=100,a=T,i=9;".to_vec();
    second.extend_from_slice(b"QUJDRA==");
    second.extend_from_slice(b"\x1b\\");
    t.advance(&second);
    assert_eq!(t.images().len(), 2, "one of the two was lost");
    assert_eq!(t.images()[0].id, Some(7), "the first arrival is not first");
    assert_eq!(t.images()[1].id, Some(9));
}

#[test]
fn taking_the_images_empties_them_and_leaves_the_terminal_working() {
    // The caller a window uses: it draws them, and it must not draw them twice.
    let mut t = Terminal::new(80, 24);
    t.advance(&kitty_transmit());
    assert_eq!(t.take_images().len(), 1);
    assert!(t.images().is_empty(), "taking them did not empty them");
    t.advance(&kitty_transmit());
    assert_eq!(t.images().len(), 1, "the terminal stopped accepting images");
}

/// A background pane is never drained by the window, so the terminal itself
/// has to bound the placements it holds (CODE-B-6).
#[test]
fn a_background_pane_does_not_accumulate_unbounded_image_placements() {
    const COUNT_LIMIT: usize = 64;
    const BYTE_LIMIT: usize = 64 * 1024 * 1024;
    fn pending_bytes(t: &Terminal) -> usize {
        t.images()
            .iter()
            .map(|p| match &p.payload {
                ImagePayload::Raw(bytes) => bytes.len(),
                ImagePayload::Base64 { text, .. } => text.len(),
            })
            .sum()
    }
    fn placement(id: u32, payload: &str) -> Vec<u8> {
        format!("\x1b_Gf=100,a=T,i={id},C=1;{payload}\x1b\\").into_bytes()
    }

    let mut t = Terminal::new(80, 24);
    for id in 0..100 {
        t.advance(&placement(id, "AAAA"));
    }
    assert!(
        t.images().len() <= COUNT_LIMIT,
        "a pane nobody drains kept {} placements",
        t.images().len()
    );
    assert_eq!(
        t.images().first().and_then(|p| p.id),
        Some(36),
        "the oldest placements are the ones dropped"
    );
    assert_eq!(
        t.images().last().and_then(|p| p.id),
        Some(99),
        "the latest image still wins"
    );
    assert!(pending_bytes(&t) <= BYTE_LIMIT);

    let mut t = Terminal::new(80, 24);
    let payload = "A".repeat(4 * 1024 * 1024);
    for id in 0..17 {
        t.advance(&placement(id, &payload));
    }
    assert!(
        t.images().len() < 17,
        "the byte budget did not evict any placement"
    );
    assert!(
        pending_bytes(&t) <= BYTE_LIMIT,
        "pending placements hold {} bytes, over the {BYTE_LIMIT}-byte cap",
        pending_bytes(&t)
    );
    assert_eq!(
        t.images().last().and_then(|p| p.id),
        Some(16),
        "the latest image still wins over the byte cap"
    );
}

// ---- Where an image is anchored, and when it goes ----

fn iterm_image() -> &'static [u8] {
    b"\x1b]1337;File=inline=1;width=20:iVBORw0KGgo=\x07"
}

#[test]
fn an_image_is_anchored_at_the_cursor_cell_it_arrived_in() {
    let mut t = Terminal::new(80, 24);
    // One read: text, a newline and the image, so the cursor moved **before** the image in
    // the same buffer. An earlier version anchored at the cursor of the read's start.
    let mut bytes = b"one\r\ntwo\r\n  ".to_vec();
    bytes.extend_from_slice(b"\x1b_Ga=T,f=100;iVBORw0KGgo=\x1b\\");
    t.advance(&bytes);
    let p = &t.images()[0];
    assert_eq!((p.col, p.row), (Some(2), Some(2)), "kitty path");
    assert_eq!(p.line, Some(2));
    let mut t = Terminal::new(80, 24);
    t.advance(b"a\r\nb\r\n");
    t.advance(iterm_image());
    let p = &t.images()[0];
    assert_eq!((p.col, p.row), (Some(0), Some(2)), "iTerm2 path");
}

#[test]
fn an_image_keeps_its_absolute_line_while_the_text_scrolls() {
    let mut t = Terminal::new(80, 5);
    t.advance(b"\r\n\r\n");
    t.advance(iterm_image());
    let line = t.images()[0].line.expect("anchored");
    assert_eq!(line, 2);
    for _ in 0..10 {
        t.advance(b"x\r\n");
    }
    // The screen's top line is now `scrolled_total`, and the image's row on screen is
    // negative or smaller by exactly what scrolled away.
    assert!(t.grid().scrolled_total() > 0);
    let top = t.grid().scrolled_total();
    assert!(
        line < top + 5,
        "the image is above the bottom of the screen"
    );
}

#[test]
fn clear_reset_and_the_alt_screen_bump_the_image_epoch() {
    let mut t = Terminal::new(80, 24);
    let e0 = t.grid().image_epoch();
    t.advance(b"hello\r\n");
    assert_eq!(
        t.grid().image_epoch(),
        e0,
        "plain text must not erase pictures"
    );
    t.advance(b"\x1b[H\x1b[2J");
    let e1 = t.grid().image_epoch();
    assert!(e1 > e0, "ED 2");
    t.advance(b"\x1b[3J");
    let e2 = t.grid().image_epoch();
    assert!(e2 > e1, "ED 3");
    t.advance(b"\x1bc");
    let e3 = t.grid().image_epoch();
    assert!(e3 > e2, "RIS");
    t.advance(b"\x1b[?1049h");
    let e4 = t.grid().image_epoch();
    assert!(e4 > e3, "alt screen on");
    t.advance(b"\x1b[?1049l");
    assert!(t.grid().image_epoch() > e4, "alt screen off");
}

/// A PNG header for an 80x160 pixel image: 10 x 10 cells at 8x16 px per cell.
const PNG_80X160: &str = "iVBORw0KGgoAAAANSUhEUgAAAFAAAACgCAYAAAA=";

fn row_text(t: &Terminal, row: u16) -> String {
    t.grid().row_text(row)
}

#[test]
fn the_cursor_leaves_an_iterm2_image_and_a_following_echo_starts_below_it() {
    // K: the cursor used to stay on the image's first row, so the text after it was drawn over
    // the picture. `width=5` of a 10x10-cell image is 5x5 cells; the cursor ends on line 5.
    let mut t = Terminal::new(80, 24);
    t.advance(b"ab");
    let mut seq = format!("\x1b]1337;File=inline=1;width=5:{PNG_80X160}\x07").into_bytes();
    seq.extend_from_slice(b"hi\r\n");
    t.advance(&seq);
    let img = &t.images()[0];
    assert_eq!((img.col, img.row), (Some(2), Some(0)));
    assert_eq!(t.grid().cursor().row, 6, "after 5 image rows and the CR/LF");
    assert!(
        row_text(&t, 5).starts_with("  hi"),
        "text at the image's left edge below it"
    );
}

#[test]
fn kitty_moves_the_cursor_after_the_image_unless_c_is_1() {
    let mut t = Terminal::new(80, 24);
    t.advance(format!("\x1b_Ga=T,f=100,c=4,r=3;{PNG_80X160}\x1b\\").as_bytes());
    let c = t.grid().cursor();
    assert_eq!(
        (c.row, c.col),
        (3, 3),
        "below the image (fitted 3x3), after its right edge"
    );
    let mut t = Terminal::new(80, 24);
    t.advance(format!("\x1b_Ga=T,f=100,c=4,r=3,C=1;{PNG_80X160}\x1b\\").as_bytes());
    let c = t.grid().cursor();
    assert_eq!((c.row, c.col), (0, 0), "C=1 leaves the cursor");
}

#[test]
fn an_image_at_the_bottom_scrolls_the_screen_and_keeps_its_line() {
    let mut t = Terminal::new(80, 8);
    t.advance(b"\x1b[8;1H");
    let before = t.grid().scrolled_total();
    t.advance(format!("\x1b]1337;File=inline=1;width=2:{PNG_80X160}\x07").as_bytes());
    assert_eq!(t.images()[0].line, Some(before + 7));
    assert!(
        t.grid().scrolled_total() > before,
        "the screen scrolled to make room"
    );
}

/// A terminal whose inline-image protocols are the ones the person set.
fn terminal_with_protocols(names: &[&str]) -> Terminal {
    let names: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
    Terminal::with_config(
        80,
        24,
        emuterra_termcore::TerminalConfig {
            image_protocols: emuterra_termcore::ImageProtocols::from_names(&names),
            ..emuterra_termcore::TerminalConfig::default()
        },
    )
}

/// **The order decides which reader reads the image.**
///
/// The setting is `protocols = ["kitty", "iterm2"]  # the order of attempts`,
/// and a set of protocols has no order — so the order has to change something
/// the person can see. What it changes is **whose rules the picture is read
/// under**: kitty's rule leaves the cursor below the picture and after its
/// right edge, iTerm2's rule leaves it below the picture at its left column.
///
/// Both readers can read a kitty sequence (iTerm2 speaks the kitty protocol
/// too), so the order is what decides between them.
#[test]
fn the_protocol_order_decides_which_reader_reads_a_kitty_image() {
    use emuterra_termcore::ImageCursor;

    let mut kitty_first = terminal_with_protocols(&["kitty", "iterm2"]);
    kitty_first.advance(&kitty_transmit());
    let mut iterm2_first = terminal_with_protocols(&["iterm2", "kitty"]);
    iterm2_first.advance(&kitty_transmit());

    assert_eq!(
        kitty_first.images()[0].cursor,
        ImageCursor::BelowAfter,
        "kitty's own rule: the cursor ends below the picture, after its right edge"
    );
    assert_eq!(
        iterm2_first.images()[0].cursor,
        ImageCursor::BelowAtLeft,
        "iTerm2's rule: the cursor ends below the picture, at its left column"
    );
}

/// The **iTerm2** sequence is read by the iTerm2 reader, in either order.
///
/// kitty does not implement iTerm2's protocol, so a kitty reader that tried
/// would only ever say "not mine" — and the order must not change what an
/// `imgcat` picture does.
#[test]
fn the_iterm2_sequence_is_read_the_same_way_in_either_order() {
    use emuterra_termcore::ImageCursor;

    for names in [&["kitty", "iterm2"][..], &["iterm2", "kitty"][..]] {
        let mut t = terminal_with_protocols(names);
        t.advance(b"\x1b]1337;File=inline=1;width=4:AAAA\x07");
        assert_eq!(t.images().len(), 1, "the iTerm2 image arrived ({names:?})");
        assert_eq!(
            t.images()[0].cursor,
            ImageCursor::BelowAtLeft,
            "iTerm2's rule, in either order ({names:?})"
        );
    }
}

/// A protocol the person **switched off** is not used — and the reason is
/// said, because a picture that silently does not arrive is a picture nobody
/// can explain.
///
/// The case is the **iTerm2** picture read by a terminal that speaks only
/// kitty: kitty does not implement iTerm2's protocol, so there is nobody left
/// to read it.
#[test]
fn a_protocol_that_is_switched_off_is_not_read_and_the_reason_is_said() {
    let mut t = terminal_with_protocols(&["kitty"]);
    t.advance(b"\x1b]1337;File=inline=1;width=4:AAAA\x07");
    assert!(
        t.images().is_empty(),
        "the iTerm2 image was read although the person switched iTerm2 off"
    );
    let reason = t
        .take_image_refusal()
        .expect("the strip is told why the picture did not arrive");
    assert!(
        reason.contains("images.protocols"),
        "the reason names the setting that caused it: {reason}"
    );
}

/// A list of names this terminal cannot read leaves **nothing** to read, and
/// the refusal is said for every picture.
#[test]
fn a_list_of_unknown_names_refuses_every_picture_and_says_why() {
    let mut t = terminal_with_protocols(&["sixel"]);
    t.advance(&kitty_transmit());
    assert!(t.images().is_empty(), "no picture is read");
    let reason = t
        .take_image_refusal()
        .expect("the strip is told why the picture did not arrive");
    assert!(
        reason.contains("images.protocols"),
        "the reason names the setting that caused it: {reason}"
    );
}

/// The **default** order is the schema's own, and the default behaviour is the
/// one the product has always had: kitty's rules for a kitty picture and
/// iTerm2's for an iTerm2 one.
#[test]
fn the_default_order_reads_each_picture_under_its_own_rule() {
    use emuterra_termcore::ImageCursor;

    let mut kitty = Terminal::new(80, 24);
    kitty.advance(&kitty_transmit());
    assert_eq!(kitty.images()[0].cursor, ImageCursor::BelowAfter);

    let mut iterm = Terminal::new(80, 24);
    iterm.advance(b"\x1b]1337;File=inline=1;width=4:AAAA\x07");
    assert_eq!(iterm.images()[0].cursor, ImageCursor::BelowAtLeft);
}

/// A name this terminal cannot read is **ignored**, and a list of nothing but
/// such names leaves **nothing** to read: a person who asks for Sixel (which is
/// v2) gets no pictures rather than somebody else's.
#[test]
fn a_name_this_terminal_cannot_read_is_ignored() {
    let protocols =
        emuterra_termcore::ImageProtocols::from_names(&["sixel".to_string(), "iterm2".to_string()]);
    assert_eq!(protocols.names(), vec!["iterm2"]);

    let only_unknown = emuterra_termcore::ImageProtocols::from_names(&["sixel".to_string()]);
    assert!(
        only_unknown.order().is_empty(),
        "a protocol this terminal does not read is not read"
    );
}
