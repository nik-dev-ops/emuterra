//! The **Device Attributes** queries — a program asking the terminal what it is.
//!
//! ## Why this matters
//!
//! A program asks "who are you" before it draws, and a terminal that does not
//! answer leaves the program waiting. `vim`, `tmux` and `tput` all probe the
//! terminal first, and the answer decides which capability set they use: a
//! program that gets no answer falls back to a safer and uglier mode, and one
//! that treats the question as a handshake waits for ever.
//!
//! The answers go back through the **same** channel as every other reply
//! (`Terminal::take_replies`), so the window writes them to the program
//! without knowing what they are.
//!
//! ## What is answered, and what is not
//!
//! | Query | Question | Answer |
//! |-------|----------|--------|
//! | `CSI c` | the **primary** DA — what the terminal *is* | `CSI ? 62 ; 1 ; 2 ; 6 ; 22 c` |
//! | `CSI > 0 c` | the **secondary** DA — the terminal's identification code | `CSI > 1 ; 1 ; 0 c` |
//! | `CSI = 0 c` | the **tertiary** DA — the terminal *unit* id | not answered |
//!
//! The tertiary DA asks for a site code and a serial number, and this terminal has neither to
//! report; a query that is not answered is legal, and the parser says so in its own comment.

use emuterra_termcore::Terminal;

/// The replies the terminal owes the program, as text.
fn replies(t: &mut Terminal) -> Vec<String> {
    t.take_replies()
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect()
}

/// The primary DA is answered with the terminal's identity.
///
/// The answer is the VT220 class answer — `62` for the class, then the
/// features the terminal has — and it is one string, because the program on
/// the other end reads it as one string.
#[test]
fn the_primary_device_attributes_query_is_answered_with_the_identity() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[c");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[?62;1;2;6;22c".to_string()],
        "the terminal did not answer the primary device attributes query"
    );
}

/// The query with a parameter is the same question.
///
/// `CSI 0 c` is what `ctlseqs` calls the request ("`Ps = 0` or omitted ⇒
/// request attributes from terminal"), and it must not be a question the
/// terminal leaves unanswered.
#[test]
fn the_primary_query_with_a_parameter_is_the_same_question() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[0c");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[?62;1;2;6;22c".to_string()],
        "`CSI 0 c` is the request, and it must be answered like the bare form"
    );
}

/// The secondary DA is answered with the terminal's identification code.
///
/// `ctlseqs` gives the form `CSI > Pp ; Pv ; Pc c`: the terminal type, the
/// version and the ROM cartridge registration number, which in a DEC terminal
/// is always zero.
#[test]
fn the_secondary_device_attributes_query_is_answered_with_the_identification_code() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[>0c");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[>1;1;0c".to_string()],
        "the terminal did not answer the secondary device attributes query"
    );
}

/// The answer is the same **every** time, and the same whatever the terminal
/// knows at the time.
///
/// A program may ask twice — `vim` does, and so does a shell that probes on
/// every prompt — and it must get the same answer both times. It must also
/// get that answer **before** the window has measured anything: the identity
/// is a property of the terminal, not of the moment the question arrives, so
/// an answer that waited for the window's measurement would be a different
/// answer on a slow start.
#[test]
fn the_answer_is_the_same_whether_the_terminal_knows_anything_yet_or_not() {
    let mut t = Terminal::new(120, 40);
    // Before the window has measured a cell: the answer is the identity.
    t.advance(b"\x1b[c");
    let first = replies(&mut t);
    // After it has: the answer is still the identity.
    t.set_cell_pixels(10, 20);
    t.advance(b"\x1b[c");
    let second = replies(&mut t);
    // And asked twice in a row, the two answers are the same bytes.
    t.advance(b"\x1b[c");
    t.advance(b"\x1b[c");
    let third = replies(&mut t);

    assert_eq!(first, vec!["\x1b[?62;1;2;6;22c".to_string()]);
    assert_eq!(
        second, first,
        "the answer changed once the window had measured the cell"
    );
    assert_eq!(
        third,
        vec![
            "\x1b[?62;1;2;6;22c".to_string(),
            "\x1b[?62;1;2;6;22c".to_string()
        ],
        "two questions got two different answers"
    );
}

/// A letter `c` in the text is **not** a query.
///
/// The byte `c` is the most ordinary byte there is, and a terminal that
/// answered every one of them would answer every line of every program's
/// output.
#[test]
fn a_c_in_the_text_is_not_a_query() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"echo c && cat -c file");
    assert!(
        replies(&mut t).is_empty(),
        "the terminal answered a letter in the text: {:?}",
        replies(&mut t)
    );
}

/// The tertiary DA is **not** answered, and that is deliberate.
///
/// `CSI = Ps c` asks for the terminal unit id — a site code and a serial
/// number. This terminal has neither, and the query is answered with nothing
/// rather than with a made-up id: a program that reads a serial number out of
/// an answer believes it.
#[test]
fn the_tertiary_device_attributes_query_is_not_answered() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[=0c");
    assert!(
        replies(&mut t).is_empty(),
        "the terminal answered a query it does not implement: {:?}",
        replies(&mut t)
    );
}

/// The **cursor position** query and the **window size** query still answer.
///
/// They are the same queue and the same block of the parser, and a change
/// that added the DA answers and broke these would be a change nobody notices
/// until a program hangs.
#[test]
fn the_other_device_queries_still_answer() {
    let mut t = Terminal::new(120, 40);
    t.advance(b"\x1b[5;7H\x1b[6n");
    t.advance(b"\x1b[18t");
    assert_eq!(
        replies(&mut t),
        vec!["\x1b[5;7R".to_string(), "\x1b[8;40;120t".to_string()],
        "the DA answers took the place of the other queries"
    );
}
