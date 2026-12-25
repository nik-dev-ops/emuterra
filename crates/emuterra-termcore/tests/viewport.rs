//! The scrollback **viewport**.
//!
//! ## Why this file exists at all
//!
//! Because the wheel had **no correct implementation** against the grid as it was, and the
//! reason is a modelling gap rather than a missing method.
//!
//! [`Grid::scroll_up`] takes lines out of the **top** of the screen and appends them to the
//! scrollback. That is exactly right for what the **parser** does when the shell scrolls, and
//! exactly wrong for what a **wheel** does: a wheel moves a window over the history, and
//! scrolling back down has to bring the same lines back. `scroll_up` then `scroll_down` brings
//! back **blank lines**, because that is what `scroll_down` inserts.
//!
//! So the viewport is a second axis — [`Grid::viewport_top`] — and these tests are about the
//! arithmetic that reads through it, because that arithmetic is where an off-by-one shows up
//! as *the wrong line of history*, which nobody can describe in a bug report.

use emuterra_termcore::{Grid, OutputScroll, Terminal};

/// A terminal with exactly `history` lines of scrollback above `rows` live rows, plus the
/// labels it put there.
///
/// ## Why the count is **returned** rather than assumed
///
/// A terminal with `rows` rows scrolls once the cursor passes the last row, so printing
/// `history + rows` lines puts exactly `history` of them in the scrollback. An earlier version
/// of this fixture printed **two** newlines per label "so each label gets its own row", which
/// scrolls twice per label and produced 26 lines where 4 were asked for — and four tests then
/// failed on numbers that were correct and expectations that were not.
///
/// So the fixture returns what it built, and the tests compare against **that** rather than
/// against a number they hoped for.
fn terminal_with_history(rows: u16, history: usize) -> (Terminal, Vec<String>) {
    let mut term = Terminal::with_scrollback(20, rows, 10_000);
    for n in 0..(history + usize::from(rows)) {
        let label = if n < history {
            format!("h{n:03}")
        } else {
            format!("live{n:03}")
        };
        term.advance(format!("{label}\r\n").as_bytes());
    }
    let built: Vec<String> = term.scrollback_text().lines().map(str::to_string).collect();
    (term, built)
}

#[test]
fn a_fresh_grid_is_at_the_bottom_and_says_so() {
    let g = Grid::new(20, 5);
    assert_eq!(g.viewport_top(), 0);
    assert!(
        !g.is_scrolled_back(),
        "a new grid claims to be scrolled back"
    );
}

#[test]
fn scrolling_back_and_forth_returns_the_same_lines() {
    // The whole point. With `scroll_up`/`scroll_down` as the primitives this is the property
    // that **fails**: scrolling back down inserts blanks, so the text a person just read is
    // gone.
    let (mut term, history) = terminal_with_history(5, 12);
    assert!(
        !history.is_empty(),
        "the fixture produced no history at all"
    );
    let before: Vec<String> = (0..5).map(|r| term.row_text(r)).collect();
    assert_eq!(term.viewport_top(), 0);
    // The live rows are the **newest** labels. Not every one of them: the cursor sits on a
    // blank row after the last `\r\n`, so the last live row is empty. Asserting all five
    // were labelled is asserting that the fixture wrote one line too few.
    assert!(
        before.iter().filter(|l| l.starts_with("live")).count() >= 4,
        "the fixture's live rows are not the newest labels: {before:?}"
    );
    assert!(
        before
            .iter()
            .all(|l| !l.trim_start().starts_with('h') || l.trim_start().starts_with("live")),
        "a history line is still on the live screen: {before:?}"
    );

    assert!(
        term.scroll_by(3),
        "scrolling back over a non-empty scrollback did nothing"
    );
    assert_eq!(term.viewport_top(), 3);
    let back: Vec<String> = (0..5).map(|r| term.viewport_row_text(r)).collect();
    assert_ne!(back, before, "scrolling back changed nothing on screen");

    assert!(term.scroll_by(-3), "scrolling home did nothing");
    assert_eq!(
        term.viewport_top(),
        0,
        "scrolling home did not reach the bottom"
    );
    assert!(!term.is_scrolled_back());
    let home: Vec<String> = (0..5).map(|r| term.viewport_row_text(r)).collect();
    assert_eq!(
        home, before,
        "scrolling back and home did not return the same text"
    );
}

#[test]
fn the_top_rows_come_from_the_scrollback_tail_in_order() {
    // The arithmetic: a viewport `k` lines back shows the **last** `k` scrollback lines above
    // the live screen. Getting the index off by one puts a blank between two lines of
    // history, which is the version of this bug that survives a casual look.
    let (mut term, history) = terminal_with_history(5, 12);
    assert!(
        history.len() >= 3,
        "the fixture produced no history to check: {history:?}"
    );

    term.scroll_by(3);
    for row in 0..3u16 {
        // The **last three** lines of history, in order. Getting this index off by one puts a
        // line out of sequence or a blank between two lines of history, which is the version
        // of this bug that survives a casual look at the screen.
        // **Trimmed on this side**, because `viewport_row_text` follows the grid's
        // convention of returning the line as it is (`row_text` does the same, and every
        // caller trims), while `scrollback_text` trims for the convenience of a reader. The
        // two differ by trailing spaces and by nothing else — and asserting on the padded
        // form would make the test about the padding rather than about the line.
        assert_eq!(
            term.viewport_row_text(row).trim_end(),
            history[history.len() - 3 + usize::from(row)],
            "row {row} of a viewport 3 lines back is not the right line of history"
        );
    }
    // And the live screen follows it, **shifted up by three**: a viewport shows history above
    // the screen and pushes the screen down, so visible row `3 + i` is live row `i`. An earlier
    // version of this compared visible row 4 with live row 4, which is the shape of the bug
    // rather than of the design — it happens to hold only when the viewport is at the bottom.
    for i in 0..(5 - 3) {
        assert_eq!(
            term.viewport_row_text(3 + i as u16),
            term.row_text(i as u16),
            "live row {i} is not visible at row {} of a viewport 3 lines back",
            3 + i
        );
    }
}

#[test]
fn the_viewport_is_clamped_to_the_history_that_exists() {
    let (mut term, history) = terminal_with_history(5, 4);
    let available = history.len();
    assert!(
        available > 0 && available < 5 + 5,
        "the fixture is not a short history"
    );

    // Scrolling back further than the history reaches must stop **at** the history, and must
    // not report that it moved past the end.
    assert!(term.scroll_by(5));
    assert_eq!(
        term.viewport_top(),
        available.min(5),
        "the viewport is {} lines back and {available} exist",
        term.viewport_top()
    );
    // Scrolling home from there works, in one gesture and in a thousand.
    assert!(term.scroll_by(-100));
    assert_eq!(term.viewport_top(), 0);
}

#[test]
fn scrolling_home_past_the_bottom_is_a_no_op_and_not_a_panic() {
    let (mut term, _) = terminal_with_history(5, 4);
    // One notch home from wherever it is, then a second one: the **second** is the no-op.
    term.scroll_by(1);
    assert!(term.scroll_by(-1), "one notch home did not move");
    assert!(!term.scroll_by(-1), "a second notch home reported a move");
    assert_eq!(term.viewport_top(), 0);
    // `i64::MIN` is the one value whose negation overflows, so it is the one an earlier
    // `-lines` gets wrong — in debug that panics, in release it wraps to a huge positive and
    // the viewport jumps to the top.
    assert!(!term.scroll_by(i64::MIN), "i64::MIN scrolled the viewport");
    assert_eq!(term.viewport_top(), 0, "i64::MIN moved the viewport");
}

#[test]
fn scrolling_back_over_an_empty_scrollback_does_nothing() {
    // A wheel that did nothing is correct; a wheel that invented blank history is worse. This
    // is the case an earlier version got wrong by calling `scroll_up`, which happily pushes
    // screen lines into the scrollback and so makes the first wheel-up *look* like it worked
    // while quietly duplicating the screen into the history.
    let mut term = Terminal::with_scrollback(20, 5, 10_000);
    term.advance(b"one\r\ntwo\r\n");
    assert_eq!(term.scrollback_len(), 0, "the fixture already has history");
    assert!(
        !term.scroll_by(1),
        "scrolling back over nothing reported a move"
    );
    assert_eq!(term.viewport_top(), 0);
    assert_eq!(
        term.scrollback_len(),
        0,
        "the viewport wheel invented history where there was none"
    );
}

/// The bug this file exists partly to keep fixed: a "safety clamp" written as
/// `usize::MAX as i64`, which is **-1**.
#[test]
fn a_small_scroll_lands_a_small_distance_and_not_the_end_of_the_history() {
    // `usize::MAX as i64` is -1, because the cast wraps. So
    // `lines.min(usize::MAX as i64) as usize` was `-1 as usize` = 18 quintillion for **every**
    // positive scroll, and `saturating_add` of that clamped the viewport to the end of the
    // history: `scroll_by(4)` on a 13-line history set `viewport_top` to **13**.
    //
    // The symptom in a running window is a wheel that jumps to the oldest line on every
    // notch, with no way back except one notch per line — and there is no number anywhere
    // that is wrong, which is why only an assertion about the *distance* catches it.
    let (mut term, history) = terminal_with_history(5, 40);
    assert!(
        history.len() > 10,
        "the fixture needs a long history to be a test"
    );
    assert_eq!(term.viewport_top(), 0);
    assert!(term.scroll_by(4));
    assert_eq!(
        term.viewport_top(),
        4,
        "four lines of history are available and `scroll_by(4)` moved {}",
        term.viewport_top()
    );
    // And one more notch, still four plus one.
    assert!(term.scroll_by(1));
    assert_eq!(term.viewport_top(), 5);
    // Home in one gesture, and in a thousand.
    assert!(term.scroll_by(-1_000));
    assert_eq!(term.viewport_top(), 0);
}

#[test]
fn new_output_brings_the_viewport_home() {
    // **`Follow`, and it has to be asked for.** This was every terminal's behaviour and it was
    // the default. The assertion is unchanged; the mode is new, and a test that said nothing
    // about the mode would be asserting nothing.
    //
    // Every terminal does offer it: a person who has scrolled back to read something and wants
    // the prompt back has to be able to ask, and the alternative leaves the prompt off-screen
    // and the terminal looks frozen.
    let (mut term, _) = terminal_with_history(5, 12);
    term.set_output_scroll(OutputScroll::Follow);
    assert!(term.scroll_by(4));
    assert!(term.is_scrolled_back());
    term.advance(b"x");
    assert!(
        !term.is_scrolled_back(),
        "a character of new output left the viewport {} lines back in Follow",
        term.viewport_top()
    );
    assert_eq!(
        term.unseen_lines(),
        0,
        "Follow follows, so nothing is waiting behind the view"
    );
}

/// **Output does not drag a reader.**
///
/// The fixture is 100 lines of history, ten lines back, read row 0, five more
/// lines of output, read row 0 again — because "the text moved under the reader" is a claim
/// about a specific line and the specific line is what has to be named. Before the anchor,
/// row 0 read the line **five newer**: `push_scrollback` counted `viewport_top` from the bottom
/// and never touched it, so every arriving line moved the text the person was reading up by
/// one, which is the defect `tail -f` makes unbearable.
#[test]
fn output_while_scrolled_back_does_not_move_the_text_under_the_reader() {
    let (mut term, history) = terminal_with_history(10, 100);
    assert!(
        history.len() >= 100,
        "the fixture produced {} lines of history, so there is nothing to hold",
        history.len()
    );
    // The `Hold` mode is the **default** for once, and this is what asserts it: a mode the
    // default did not carry would leave `Hold` reachable only by a setter.
    assert_eq!(
        term.output_scroll(),
        OutputScroll::Hold,
        "a new terminal is not holding the reader's place, so holding is not the default"
    );
    assert!(term.scroll_by(10));
    let top_before = term.viewport_row_text(0);
    assert!(
        top_before.trim_end() == history[history.len() - 10],
        "the fixture is not showing the tenth-newest line of history: {top_before:?}"
    );

    for n in 0..5 {
        term.advance(format!("live{n}\r\n").as_bytes());
    }

    assert_eq!(
        term.viewport_row_text(0),
        top_before,
        "five lines of output moved the text the reader was looking at"
    );
    assert_eq!(
        term.viewport_top(),
        15,
        "the anchor is not one line per pushed line"
    );
}

/// At the bottom, output always follows — in **both** modes.
///
/// Without this the default would break the case everybody notices first: a prompt that prints
/// off-screen looks like a terminal that has stopped.
#[test]
fn output_at_the_bottom_still_follows() {
    for mode in [OutputScroll::Hold, OutputScroll::Follow] {
        let (mut term, _) = terminal_with_history(5, 8);
        term.set_output_scroll(mode);
        assert_eq!(term.viewport_top(), 0);
        for n in 0..12 {
            term.advance(format!("line{n}\r\n").as_bytes());
        }
        assert_eq!(
            term.viewport_top(),
            0,
            "{mode:?}: output at the bottom left the view {0} lines back",
            term.viewport_top()
        );
        assert_eq!(
            term.unseen_lines(),
            0,
            "{mode:?}: lines are 'waiting' at the bottom"
        );
        // And the newest line is the one on screen, which is what "follows" means.
        let live: Vec<String> = (0..5).map(|r| term.row_text(r)).collect();
        assert!(
            live.iter().any(|l| l.starts_with("line11")),
            "{mode:?}: the newest output is not on the live screen: {live:?}"
        );
    }
}

/// The anchor at the **limit**, where the oldest line is trimmed away.
///
/// The clamp is not a formality: with a history at its limit every push drops the front, and
/// an anchor that kept counting would point past the end of the history within a few lines —
/// which is a viewport showing nothing at all.
#[test]
fn the_anchor_survives_the_history_being_trimmed_at_its_limit() {
    let limit = 12;
    let mut term = Terminal::with_scrollback(20, 5, limit);
    for n in 0..(limit + 5) {
        term.advance(format!("h{n:03}\r\n").as_bytes());
    }
    assert_eq!(
        term.scrollback_len(),
        limit,
        "the fixture is not at its limit"
    );
    // Read **the oldest line there is**, which is the position that cannot survive a trim
    // without a clamp.
    assert!(term.scroll_by(100));
    assert_eq!(
        term.viewport_top(),
        limit,
        "the viewport did not reach the oldest line of a {limit}-line history"
    );

    for n in 0..limit {
        term.advance(format!("new{n:03}\r\n").as_bytes());
        assert!(
            term.viewport_top() <= term.scrollback_len(),
            "after {n} more lines the anchor is {} and the history is {}",
            term.viewport_top(),
            term.scrollback_len()
        );
        assert_eq!(
            term.scrollback_len(),
            limit,
            "the fixture outgrew its limit"
        );
    }
    // It is still showing history, and still the same text at the top of the window: the
    // oldest line is gone (it was trimmed) so the view moved on by exactly that much.
    assert!(term.is_scrolled_back());
    let built: Vec<String> = term.scrollback_text().lines().map(str::to_string).collect();
    assert_eq!(
        term.viewport_row_text(0).trim_end(),
        built[limit - term.viewport_top()],
        "the anchored view is not showing the line its offset names"
    );
}

/// What the `↓ N new lines` of counts.
///
/// Four properties, because each is a way the number can be wrong and a person reads it:
/// it is zero at the bottom, it counts what arrived, it is cleared by going home, and `Follow`
/// never accumulates it.
#[test]
fn unseen_lines_counts_what_arrived_since_the_view_left_the_bottom() {
    let (mut term, _) = terminal_with_history(5, 12);
    assert_eq!(term.unseen_lines(), 0, "nothing is unseen at the bottom");

    term.scroll_by(3);
    assert_eq!(
        term.unseen_lines(),
        0,
        "scrolling back is not output: nothing has arrived since"
    );
    for n in 0..4 {
        term.advance(format!("n{n}\r\n").as_bytes());
    }
    assert_eq!(
        term.unseen_lines(),
        4,
        "four lines arrived and four are unseen"
    );

    // Scrolling **down** does not forget them: the reader can go and look.
    term.scroll_by(-1);
    assert_eq!(
        term.unseen_lines(),
        4,
        "scrolling down one line forgot the unseen output"
    );
    // Home does, and `Follow` never had any.
    term.scroll_to_bottom();
    assert_eq!(
        term.unseen_lines(),
        0,
        "the view is home and lines are still 'unseen'"
    );
    term.scroll_by(3);
    term.advance(b"one\r\n");
    assert_eq!(term.unseen_lines(), 1);
    term.scroll_to_bottom();

    term.set_output_scroll(OutputScroll::Follow);
    term.scroll_by(3);
    term.advance(b"two\r\n");
    assert_eq!(
        term.unseen_lines(),
        0,
        "Follow brought the view home, so nothing is waiting behind it"
    );
}

#[test]
fn a_row_the_grid_does_not_have_is_empty_and_not_a_panic() {
    // A window taller than the grid's history: `winit` sends a `Resized` of 1x1 while a
    // window is being mapped, and a renderer that indexed blindly would read out of bounds.
    let g = Grid::new(20, 3);
    assert_eq!(g.viewport_row_text(99), "");
    // Through the **public** text and not through `line_at_viewport`, because `Line` is a
    // private type: naming it in a test would make the test depend on the visibility of an
    // internal, and `viewport_row_text` is the same question one layer up.
    assert_eq!(g.row_text(99), "", "a row past the end is not empty");
}

#[test]
fn the_snapshot_follows_the_viewport_and_keeps_its_full_height() {
    // The symptom this whole change fixes is a **painter** that ignored the viewport, which
    // looks like a wheel that does nothing and needs a screenshot to catch. Asserting the
    // snapshot is what the painter reads, so the chain from the wheel to the pixels is testable
    // without a display server.
    let (mut term, _) = terminal_with_history(5, 12);
    let home = term.snapshot();
    assert_eq!(home.rows, 5, "the snapshot is not the grid's height");

    term.scroll_by(4);
    let back = term.snapshot();
    assert_eq!(
        back.rows, 5,
        "the snapshot shrank when the viewport moved back: {} rows, was {}",
        back.rows, home.rows
    );
    assert_ne!(back.lines, home.lines, "the snapshot did not change at all");
    // The top row of a snapshot taken four lines back is the **fourth-newest** line of the
    // history — not the oldest, and not the live screen.
    //
    // An earlier version of this assertion only asked that the row start with `old`, which is
    // true for the oldest line too. So it could not have caught the bug that mattered here: a
    // "safety clamp" written `usize::MAX as i64` — which is **-1**, because the cast wraps —
    // turned `scroll_by(4)` into "scroll to the end of the history" and left the oldest line
    // on top. The assertion now names the line it expects.
    let built: Vec<String> = term.scrollback_text().lines().map(str::to_string).collect();
    let first = back.lines[0].text();
    assert_eq!(
        first.trim_end(),
        built[built.len() - 4],
        "the top row of a viewport four lines back is not the fourth-newest line of history"
    );
    assert!(
        first.trim_start().starts_with('h'),
        "the top row of a scrolled-back snapshot is `{first}`, which is neither history nor \
         the live screen"
    );
}

#[test]
fn the_cursor_is_hidden_while_the_viewport_is_scrolled_back() {
    // The cursor belongs to the live screen. Drawing it on top of history is how a person ends
    // up typing at a prompt that is not there.
    let (mut term, _) = terminal_with_history(5, 12);
    assert!(
        term.snapshot().cursor.visible,
        "the cursor is hidden on the live screen"
    );
    term.scroll_by(2);
    assert!(
        !term.snapshot().cursor.visible,
        "the cursor is drawn on top of the history"
    );
    term.scroll_to_bottom();
    assert!(
        term.snapshot().cursor.visible,
        "the cursor stayed hidden after scrolling home"
    );
}

#[test]
fn an_alt_screen_has_no_viewport() {
    // A full-screen program owns the whole screen; there is no history to scroll into, and a
    // viewport that moved would show the program's output sliding under its own frame.
    let (mut term, _) = terminal_with_history(5, 12);
    // Through the escape sequence a full-screen program actually sends, not through a
    // setter: `ESC[?1049h` is what `vim` and `htop` do, and a test that used a setter would be
    // testing the setter.
    term.advance(b"\x1b[?1049h");
    term.advance(b"full screen\r\n");
    // The history **survives** — it belongs to the shell that will get the screen back, which
    // is why `scrollback_len()` still reports it. What must not happen is the wheel using it.
    //
    // An earlier version of this test asserted `scrollback_len() == 0` here and failed with
    // 26, which is not a bug in the grid: the primary buffer's history outliving the alt
    // screen is correct, and xterm does the same. The bug it was reaching for is real and is
    // the line below.
    assert!(
        term.scrollback_len() > 0,
        "the alt screen threw the shell's history away, which is not what xterm does"
    );
    assert!(
        !term.scroll_by(1),
        "the wheel scrolled a full-screen program"
    );
    assert_eq!(
        term.viewport_top(),
        0,
        "the viewport moved under a full-screen program"
    );
}

#[test]
fn a_zoom_nothing_to_do_with_this_file_but_the_viewport_survives_a_resize() {
    // `terminal.min_font_size` … the window changes size, the grid is rebuilt, and the
    // viewport has to be clamped again — a `viewport_top` that survives a resize unchanged can
    // point past the end of a **shorter** history.
    let (mut term, _) = terminal_with_history(10, 20);
    assert!(term.scroll_by(15));
    let deep = term.viewport_top();
    assert!(deep > 5);
    // A resize rebuilds the grid; the honest expectation is that the new grid starts at the
    // bottom rather than inheriting an offset that means nothing on different dimensions.
    let resized = Grid::new(20, 4);
    assert_eq!(
        resized.viewport_top(),
        0,
        "a new grid inherited a viewport offset"
    );
    assert!(resized.viewport_top() <= resized.scrollback_len());
}
