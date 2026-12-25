//! The mode table, the `DECRQM` answer, and the bound on one escape sequence.
//!
//! ## What this file is for
//!
//! 1. **Every mode the terminal changes can be asked about.** The table in
//!    `modes.rs` is read by `set_mode` *and* by the `DECRQM` answer, so a
//!    mode cannot be settable and unanswerable.
//! 2. **`12` and `25` are two modes.** They were one arm
//!    (`12 | 25 => cursor_visible`), so a program that hid the cursor also
//!    stopped the blink.
//! 3. **The bound on one escape sequence is a number a person configures.**
//!    `terminal.max_sequence_len` existed in the schema and was read by
//!    nothing, and the bound it should have fed was a constant.
//!
//! The `DECRQM` reply format is xterm's: `CSI ? Ps ; Pm $ y` for a private
//! mode, `CSI Ps ; Pm $ y` for an ANSI one, with `Pm` `0` not recognized,
//! `1` set, `2` reset, `3` permanently set, `4` permanently reset.

use emuterra_termcore::{
    mode_of, mode_state, Limits, Mode, ModeState, Modes, MouseEncoding, MouseTracking, Terminal,
    MODES,
};

/// The `set` (`h`) sequence of a mode.
fn set(spec: &emuterra_termcore::ModeSpec) -> String {
    if spec.private {
        format!("\x1b[?{}h", spec.number)
    } else {
        format!("\x1b[{}h", spec.number)
    }
}

/// The `reset` (`l`) sequence of a mode.
fn reset(spec: &emuterra_termcore::ModeSpec) -> String {
    if spec.private {
        format!("\x1b[?{}l", spec.number)
    } else {
        format!("\x1b[{}l", spec.number)
    }
}

/// The `DECRQM` query of a mode.
fn query(spec: &emuterra_termcore::ModeSpec) -> String {
    if spec.private {
        format!("\x1b[?{}$p", spec.number)
    } else {
        format!("\x1b[{}$p", spec.number)
    }
}

/// The `DECRPM` reply a terminal owes for a mode, for the given value.
fn reply(spec: &emuterra_termcore::ModeSpec, value: u16) -> String {
    if spec.private {
        format!("\x1b[?{};{}$y", spec.number, value)
    } else {
        format!("\x1b[{};{}$y", spec.number, value)
    }
}

/// Asks the terminal for a mode's state and returns the reply's bytes.
fn ask(terminal: &mut Terminal, spec: &emuterra_termcore::ModeSpec) -> Vec<u8> {
    terminal.advance(query(spec).as_bytes());
    let replies = terminal.take_replies();
    assert_eq!(
        replies.len(),
        1,
        "a DECRQM query for mode {} must produce exactly one reply",
        spec.number
    );
    replies.into_iter().next().expect("one reply")
}

/// Every mode with a state round-trips: set → the query says `1` → reset → `2`.
///
/// The modes that have **no** state are not in this loop: `1048` saves and
/// restores the cursor and is an action, not a state, and the table says so
/// (`stateful: false`).
#[test]
fn every_mode_round_trips_set_query_and_reset() {
    for spec in MODES.iter().filter(|s| s.stateful) {
        let mut terminal = Terminal::new(20, 3);

        terminal.advance(set(spec).as_bytes());
        assert_eq!(
            ask(&mut terminal, spec),
            reply(spec, 1).as_bytes(),
            "mode {} must answer 1 (set) after it was set",
            spec.number
        );

        terminal.advance(reset(spec).as_bytes());
        assert_eq!(
            ask(&mut terminal, spec),
            reply(spec, 2).as_bytes(),
            "mode {} must answer 2 (reset) after it was reset",
            spec.number
        );
    }
}

/// A mode this terminal does not know is answered `0` and changes nothing.
///
/// `0` is xterm's "not recognized".
#[test]
fn an_unknown_mode_answers_zero_and_changes_nothing() {
    let mut terminal = Terminal::new(20, 3);
    let before = *terminal.grid().modes();

    terminal.advance(b"\x1b[?9999h");
    terminal.advance(b"\x1b[?9999l");

    assert_eq!(
        ask(
            &mut terminal,
            &emuterra_termcore::ModeSpec {
                number: 9999,
                private: true,
                mode: Mode::Unknown,
                stateful: false,
            }
        ),
        b"\x1b[?9999;0$y".to_vec(),
        "an unknown mode must be answered 0 (not recognized)"
    );

    let after = *terminal.grid().modes();
    assert_eq!(before, after, "an unknown mode must change nothing");
}

/// An unknown mode is not in the table at all, and `mode_state` says so.
#[test]
fn an_unknown_mode_has_no_state() {
    let modes = Modes::default();
    assert_eq!(mode_of(true, 9999), Mode::Unknown);
    assert_eq!(mode_of(false, 9999), Mode::Unknown);
    assert_eq!(
        mode_state(&modes, Mode::Unknown),
        ModeState::Unknown,
        "an unknown mode has no state to report"
    );
}

/// An ANSI mode is answered **without** the private marker.
///
/// `CSI 4 $ p` is the ANSI `DECRQM` and its reply is `CSI 4 ; 1 $ y`; the
/// private form carries the `?`.
#[test]
fn an_ansi_mode_is_answered_without_the_private_marker() {
    let mut terminal = Terminal::new(20, 3);
    terminal.advance(b"\x1b[4h");
    terminal.advance(b"\x1b[4$p");
    let replies = terminal.take_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0], b"\x1b[4;1$y".to_vec());

    terminal.advance(b"\x1b[4l");
    terminal.advance(b"\x1b[4$p");
    let replies = terminal.take_replies();
    assert_eq!(replies[0], b"\x1b[4;2$y".to_vec());
}

#[test]
fn underline_policy_controls_sgr_single_and_curly_styles() {
    let config = emuterra_termcore::TerminalConfig {
        underlines: emuterra_termcore::UnderlinePolicy::Distinct,
        ..Default::default()
    };
    let mut terminal = Terminal::with_config(10, 2, config);
    terminal.advance(b"\x1b[4mA\x1b[4:3mB");
    assert_eq!(
        terminal.grid().cell(0, 0).expect("A").attrs().underline(),
        emuterra_termcore::Underline::None
    );
    assert_eq!(
        terminal.grid().cell(0, 1).expect("B").attrs().underline(),
        emuterra_termcore::Underline::Curly
    );
}

/// `12` (the server-side blink) and `25` (`DECTCEM`) are two modes.
///
/// If both set `cursor_visible`, a program that hid the
/// cursor also stopped the blink and a program that asked for the blink made
/// the cursor visible.
#[test]
fn srm_and_dectcem_are_independent() {
    let mut terminal = Terminal::new(20, 3);

    terminal.advance(b"\x1b[?12l");
    assert!(
        !terminal.grid().modes().cursor_blink,
        "mode 12 must turn the server-side blink off"
    );
    assert!(
        terminal.grid().modes().cursor_visible,
        "mode 12 must not touch the cursor's visibility"
    );

    terminal.advance(b"\x1b[?25l");
    assert!(
        !terminal.grid().modes().cursor_visible,
        "mode 25 must hide the cursor"
    );
    assert!(
        !terminal.grid().modes().cursor_blink,
        "mode 25 must not touch the server-side blink"
    );

    terminal.advance(b"\x1b[?12h");
    assert!(terminal.grid().modes().cursor_blink);
    assert!(
        !terminal.grid().modes().cursor_visible,
        "turning the blink on must not show the cursor again"
    );
}

/// The mouse **tracking** modes are one value, and the mouse **encodings** are
/// independent of each other.
///
/// The tracking modes are exclusive because `MouseTracking` is one value: a
/// program that asks for `1002` is not asking for `1000` as well. The
/// encodings are not exclusive, because xterm lets a program ask for several
/// and resolves them by precedence when the report is written.
#[test]
fn the_mouse_modes_are_one_tracking_value_and_several_encodings() {
    let mut terminal = Terminal::new(20, 3);

    terminal.advance(b"\x1b[?1002h");
    assert_eq!(
        terminal.grid().modes().mouse_tracking,
        MouseTracking::Button,
        "mode 1002 must ask for the drag reports"
    );

    terminal.advance(b"\x1b[?1006h");
    terminal.advance(b"\x1b[?1016h");
    let modes = terminal.grid().modes();
    assert!(modes.mouse_encoding.contains(MouseEncoding::SGR));
    assert!(modes.mouse_encoding.contains(MouseEncoding::SGR_PIXEL));
    assert_eq!(
        modes.mouse_encoding.effective(),
        emuterra_termcore::MouseEncodingKind::SgrPixel,
        "1016 wins over 1006 — xterm's precedence"
    );

    terminal.advance(b"\x1b[?1016l");
    let modes = terminal.grid().modes();
    assert!(modes.mouse_encoding.contains(MouseEncoding::SGR));
    assert!(
        !modes.mouse_encoding.contains(MouseEncoding::SGR_PIXEL),
        "resetting 1016 must not reset 1006"
    );
}

/// The bound on one escape sequence is the number the schema configures.
#[test]
fn the_sequence_bound_keeps_what_is_under_it_and_drops_what_is_over_it() {
    let title_of = |len: usize| format!("\x1b]0;{}\x07", "a".repeat(len));

    let mut terminal = Terminal::new(20, 3);
    terminal.advance(title_of(4096).as_bytes());
    assert_eq!(
        terminal.title().len(),
        4096,
        "a payload of exactly the bound must be kept"
    );

    let mut terminal = Terminal::new(20, 3);
    terminal.advance(title_of(4097).as_bytes());
    assert_eq!(
        terminal.title(),
        "",
        "a payload of one byte over the bound must be dropped"
    );
}

/// A bound **below** the default truncates and a bound **above** it admits.
///
/// This is `terminal.max_sequence_len` doing the work it was in the schema
/// for: the number is no longer a constant in the parser.
#[test]
fn a_bound_below_the_default_truncates_and_a_bound_above_it_admits() {
    let payload = "a".repeat(4096);

    let mut terminal = Terminal::with_limits(
        20,
        3,
        Limits {
            sequence_bytes: 256,
            ..Limits::default()
        },
    );
    terminal.advance(format!("\x1b]0;{}\x07", payload).as_bytes());
    assert_eq!(
        terminal.title(),
        "",
        "a bound of 256 bytes must drop a 4096-byte payload"
    );

    let mut terminal = Terminal::with_limits(
        20,
        3,
        Limits {
            sequence_bytes: 8192,
            ..Limits::default()
        },
    );
    terminal.advance(format!("\x1b]0;{}\x07", payload).as_bytes());
    assert_eq!(
        terminal.title().len(),
        4096,
        "a bound of 8192 bytes must admit a 4096-byte payload"
    );
}

/// `IRM` (`CSI 4 h`) makes printing shift the cells to the right.
///
/// The mode has been in the parser and in `Grid::print` since the beginning
/// and **no test** ever sent it. Without the mode the same text overwrites;
/// with it, the cells that were there move right.
#[test]
fn irm_printing_shifts_the_cells_it_prints_over() {
    let mut terminal = Terminal::new(5, 3);
    terminal.advance(b"XYZ");
    terminal.advance(b"\x1b[H");
    terminal.advance(b"\x1b[4h");
    terminal.advance(b"AB");
    assert_eq!(
        terminal.row_text(0),
        "ABXYZ",
        "IRM must shift the cells to the right, not overwrite them"
    );

    // And without it, the same text overwrites.
    let mut terminal = Terminal::new(5, 3);
    terminal.advance(b"XYZ");
    terminal.advance(b"\x1b[H");
    terminal.advance(b"AB");
    assert_eq!(
        terminal.row_text(0),
        "ABZ  ",
        "without IRM the text overwrites"
    );
}

/// A terminal that does not do grapheme cluster processing must not claim it.
///
/// `terminal.grapheme_clustering` is the switch, and the switch governs the
/// **claim**: a mode the terminal answers "not recognized" about cannot be
/// set either, because a terminal that changes a mode it refuses to answer for
/// is wrong.
#[test]
fn a_terminal_without_grapheme_clustering_does_not_claim_it() {
    let limits = Limits {
        grapheme_clustering: false,
        ..Limits::default()
    };
    let mut terminal = Terminal::with_limits(20, 3, limits);

    terminal.advance(b"\x1b[?2027h");
    terminal.advance(b"\x1b[?2027$p");
    let replies = terminal.take_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(
        replies[0],
        b"\x1b[?2027;0$y".to_vec(),
        "a terminal that does not do it must answer 0 (not recognized)"
    );
    assert!(
        !terminal.grid().modes().grapheme_clustering,
        "the mode must not have been set by a terminal that refuses to claim it"
    );
}

/// The mode that has no state is answered `0`, because it is an action.
///
/// `1048` saves the cursor when it is set and restores it when it is reset;
/// there is no "is the cursor saved" question, so there is nothing to report.
#[test]
fn the_save_cursor_mode_is_an_action_and_has_no_state() {
    let spec = MODES
        .iter()
        .find(|s| s.number == 1048)
        .expect("1048 is in the table");
    assert!(!spec.stateful);
    assert_eq!(
        mode_state(&Modes::default(), Mode::SaveCursor),
        ModeState::Unknown
    );

    let mut terminal = Terminal::new(20, 3);
    terminal.advance(b"\x1b[?1048h");
    terminal.advance(b"\x1b[?1048$p");
    let replies = terminal.take_replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0], b"\x1b[?1048;0$y".to_vec());
}

// ─────────────────────────────────────────────────────────────────────────────
// DEC mode `2026` — synchronised output
// ─────────────────────────────────────────────────────────────────────────────

/// **The frame is held while a program asks for synchronised output.**
///
/// A program that redraws the whole screen — a `vim`, an `htop` — writes it in
/// pieces, and a terminal that shows every piece flickers. So the terminal
/// keeps the frame it had and shows that one until the program says it is
/// done (`CSI ? 2026 l`).
///
/// The **live** screen is still there: it is what the program wrote, and what
/// the copy buffer and the search hold. Only the picture is held back.
#[test]
fn the_frame_is_held_while_a_program_asks_for_synchronised_output() {
    let mut terminal = Terminal::new(20, 3);
    terminal.advance(b"before\r\n");
    terminal.advance(b"\x1b[?2026h");
    terminal.advance(b"after\r\n");

    assert!(
        terminal.snapshot().lines[1].text().contains("after"),
        "the live screen has what the program wrote"
    );
    assert!(
        terminal.sync_output_holding(),
        "the terminal is holding the frame"
    );
    let presented = terminal.presented_snapshot();
    assert!(
        !presented.lines[1].text().contains("after"),
        "the frame the person sees is the one from before the redraw: {:?}",
        presented.lines[1].text()
    );

    // The reset ends the hold, and the new frame is shown.
    terminal.advance(b"\x1b[?2026l");
    assert!(!terminal.sync_output_holding(), "the reset ended the hold");
    assert!(
        terminal.presented_snapshot().lines[1]
            .text()
            .contains("after"),
        "the frame the person sees is the new one"
    );
}

/// The hold has a **safety timeout**, so a program that sets the mode and
/// never resets it cannot freeze the screen for ever.
#[test]
fn the_hold_times_out_so_a_program_that_never_resets_cannot_freeze_the_screen() {
    use emuterra_termcore::DEFAULT_SYNC_OUTPUT_TIMEOUT_MS;

    let mut terminal = Terminal::new(20, 3);
    terminal.advance(b"\x1b[?2026h");
    terminal.advance(b"after\r\n");
    assert!(terminal.sync_output_holding(), "the hold began");

    std::thread::sleep(std::time::Duration::from_millis(
        DEFAULT_SYNC_OUTPUT_TIMEOUT_MS + 40,
    ));
    assert!(!terminal.sync_output_holding(), "the hold timed out");
    assert!(
        terminal.presented_snapshot().lines[0]
            .text()
            .contains("after"),
        "the live frame is shown again"
    );
}

/// The timeout is the **person's** (`terminal.sync_output_timeout_ms`), and a
/// timeout of `0` is no timeout at all: the frame is held until the program
/// resets the mode.
#[test]
fn the_timeout_is_the_persons_and_zero_is_no_timeout() {
    use emuterra_termcore::{TerminalConfig, DEFAULT_SYNC_OUTPUT_TIMEOUT_MS};

    let mut terminal = Terminal::with_config(
        20,
        3,
        TerminalConfig {
            sync_output_timeout_ms: 0,
            ..TerminalConfig::default()
        },
    );
    terminal.advance(b"[?2026h");
    terminal.advance(
        b"after
",
    );
    std::thread::sleep(std::time::Duration::from_millis(
        DEFAULT_SYNC_OUTPUT_TIMEOUT_MS + 40,
    ));
    assert!(
        terminal.sync_output_holding(),
        "a timeout of zero holds the frame until the program resets the mode"
    );
}

/// The schema's default and the engine's constant are the **same number**.
///
/// `emuterra-session` does not depend on `emuterra-termcore` — the edge would
/// put the engine into the command line's closure — so the schema's number is
/// a written-out copy of the engine's constant. A written-out copy is exactly
/// the thing that rots, so it is **checked**: the same arrangement as
/// `tests/scrollback_defaults.rs`, for the same reason.
#[test]
fn the_schema_and_the_engine_agree_on_the_hold_timeout() {
    use emuterra_termcore::DEFAULT_SYNC_OUTPUT_TIMEOUT_MS;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("the crate sits in <repo>/crates/<name>");
    let source = read_session_defaults(&root.join("crates/emuterra-session/src/defaults"))
        .expect("the schema's source is there");
    let needle = "\"terminal.sync_output_timeout_ms\",";
    let at = source
        .find(needle)
        .unwrap_or_else(|| panic!("the schema must carry the key"))
        + needle.len();
    let rest = source[at..].trim_start();
    let rest = rest
        .strip_prefix('"')
        .expect("the default is a number in quotes");
    let end = rest.find('"').expect("the default is a number in quotes");
    assert_eq!(
        rest[..end].parse::<u64>().ok(),
        Some(DEFAULT_SYNC_OUTPUT_TIMEOUT_MS),
        "the schema and the engine must agree on the hold's timeout, or the setting says          one thing and the program does another"
    );
}

/// A **full reset** ends the hold: the program that asked for it is gone, and
/// the screen the person sees must not be the frame from before the reset.
#[test]
fn a_full_reset_ends_the_hold() {
    let mut terminal = Terminal::new(20, 3);
    terminal.advance(b"\x1b[?2026h");
    terminal.advance(b"after\r\n");
    assert!(terminal.sync_output_holding(), "the hold began");
    terminal.advance(b"\x1bc");
    assert!(!terminal.sync_output_holding(), "the reset ended the hold");
}

/// An `OSC` that **never ends** must not let the parser's buffer grow without a
/// bound (CODE-B-1).
///
/// `vte` 0.15 with its `std` feature pushes every `OSC` byte into a `Vec` that is
/// only cleared when the sequence ends, and `Terminal::osc_dispatch` — the one
/// place the 4 KiB bound lives — never runs for a sequence that never ends. A
/// program that writes `ESC ] 0 ;` and then prints forever therefore grew the
/// parser's memory with everything it printed.
#[test]
fn an_unterminated_osc_never_grows_the_parser_buffer() {
    let mut terminal = Terminal::new(20, 3);
    let bound = terminal.osc_payload_bound();
    // `OSC 52` is the sequence whose dispatch is **visible**: a request reaches the
    // queue. So a flood that `vte` swallowed and dispatched at the end is one the
    // test can see, and one the guard dropped is one that leaves nothing behind.
    terminal.advance(b"\x1b]52;c;");
    let chunk = vec![b'A'; 4096];
    let mut sent = 0usize;
    while sent < 64 * 1024 * 1024 {
        terminal.advance(&chunk);
        sent += chunk.len();
        assert!(
            terminal.pending_osc_bytes() <= bound,
            "the unterminated OSC held {} bytes after {sent} were sent",
            terminal.pending_osc_bytes()
        );
    }
    // The sender finally gives up and terminates the sequence. Everything of it is
    // over the bound, so **nothing** may reach the parser.
    terminal.advance(b"\x07");
    assert!(
        terminal.take_osc52_requests().is_empty(),
        "an OSC over the bound reached the parser and was dispatched"
    );
    terminal.advance(b"\x1b]0;ok\x07");
    assert_eq!(
        terminal.title(),
        "ok",
        "the terminal must still read the next valid OSC"
    );
}

/// An `OSC` that ends **over** the bound is dropped whole, and the next one works
/// (CODE-B-1).
#[test]
fn an_osc_over_the_bound_is_dropped_and_the_next_one_still_works() {
    let mut terminal = Terminal::new(20, 3);
    let bound = terminal.osc_payload_bound();
    let mut seq = b"\x1b]0;".to_vec();
    seq.extend(std::iter::repeat_n(b'a', bound + 1));
    seq.extend_from_slice(b"\x07");
    terminal.advance(&seq);
    assert_eq!(terminal.title(), "", "an over-bound OSC must be dropped");
    assert_eq!(terminal.pending_osc_bytes(), 0, "and nothing is held");
    terminal.advance(b"\x1b]0;ok\x07");
    assert_eq!(terminal.title(), "ok");
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
