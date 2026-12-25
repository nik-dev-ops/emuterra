//! Part 2 of 4 of the settings table `SPECS`, in table order.

use super::*;

pub(super) const PART_2: &[Spec] = &[
    // ── the window chrome ────────────────────────────────────────────────────
    //
    // Every band of the window is a **height in pixels** and every colour is a
    // **hex string**, because that is what the layout function consumes and what a
    // person editing `settings.toml` can change without recompiling.
    i(
        "ui.menu_bar_height",
        "24",
        Some(0.0),
        Some(200.0),
        "Height of the menu bar (Terminal, Sessions, View, …) in px; 0 hides it.",
    ),
    i(
        "ui.toolbar_height",
        "44",
        Some(0.0),
        Some(300.0),
        "Height of the icon toolbar in px; 0 hides it.",
    ),
    i(
        "ui.quick_connect_height",
        "24",
        Some(0.0),
        Some(200.0),
        "Height of the sidebar's search band in px; 0 hides it.",
    ),
    i(
        "ui.tab_bar_height",
        "28",
        Some(0.0),
        Some(200.0),
        "Height of the session tab strip in px; 0 hides it.",
    ),
    i(
        "ui.status_bar_height",
        "20",
        Some(0.0),
        Some(200.0),
        "Height of the status strip in px; 0 hides it.",
    ),
    i(
        "ui.tree_row_height",
        "20",
        Some(8.0),
        Some(200.0),
        "Height of one row in the session tree in px.",
    ),
    i(
        "ui.tree_indent",
        "16",
        Some(4.0),
        Some(200.0),
        "Indent per level of the session tree in px.",
    ),
    // A bool and not a number: "no badges" and "one badge" are different states,
    // and a maximum of zero would have to mean the same thing as the switch being
    // off — two ways of saying one thing.
    b(
        "ui.tree_badges",
        "true",
        "Show the badges of a host in the session tree.",
    ),
    // How many badges a row **draws** before the rest are summarised as `+N`.
    //
    // The ceiling is the number of badges there are (seven), so the range stops
    // there: a value above it would promise more room than there is anything to
    // put in it.
    i(
        "ui.tree_badges_max",
        "3",
        Some(0.0),
        Some(7.0),
        "How many badges one tree row draws before the rest are summarised as \"+N\".",
    ),
    f(
        "ui.chrome_font_pt",
        "9.0",
        Some(4.0),
        Some(96.0),
        "Font size of menu, toolbar, tab and status text in pt.",
    ),
    f(
        "ui.text_gamma",
        "1.0",
        Some(1.0),
        Some(3.0),
        "The coverage curve of the chrome's labels; 1.0 is the identity.",
    ),
    i(
        "ui.tree_visible_rows",
        "0",
        Some(0.0),
        Some(1000.0),
        "Rows of the session tree that fit; 0 = as many as the sidebar holds.",
    ),
    s_colour("ui.chrome_bg", "#2b2b2b", "The colour behind the window's own chrome."),
    s_colour("ui.menu_bar_bg", "#313131", "Colour behind the menu bar, as #rrggbb; empty uses the theme's colour."),
    s_colour("ui.toolbar_bg", "#2b2b2b", "Colour behind the toolbar, as #rrggbb; empty uses the theme's colour."),
    s_colour(
        "ui.quick_connect_bg",
        "#3c3c3c",
        "The colour behind the sidebar's search band; empty uses the theme's colour.",
    ),
    s_colour("ui.sidebar_bg", "#252526", "The colour behind the session tree."),
    s_colour(
        "ui.tab_bar_bg",
        "#1e1e1e",
        "The colour behind the session tabs; empty uses the theme's colour.",
    ),
    s_colour(
        "ui.tab_active_bg",
        "#0c0c0c",
        "The active tab, which matches the terminal.",
    ),
    s_colour(
        "ui.tab_inactive_bg",
        "#2b2b2b",
        "The colour of a session tab that is not in front; empty uses the theme's colour.",
    ),
    s_colour(
        "ui.status_bar_bg",
        "#3c3c3c",
        "Colour behind the status bar, as #rrggbb; empty uses the theme's colour.",
    ),
    s_colour(
        "ui.status_date_bg",
        "#3a6ea5",
        "The colour of the date in the status strip.",
    ),
    s_colour(
        "ui.status_time_bg",
        "#2f7d32",
        "The colour of the clock in the status strip.",
    ),
    s_colour(
        "ui.status_path_bg",
        "#e6b450",
        "The colour of the path in the status strip.",
    ),
    s_colour("ui.text_primary", "#e0e0e0", "The colour of the window's own text."),
    s_colour("ui.text_muted", "#9a9a9a", "The colour of the window's secondary text."),
    s(
        "ui.font_family",
        "",
        "The font of menus, buttons and dialogs. When empty, Inter, which comes with the program.",
    ),
    s_colour(
        "ui.text_on_accent",
        "#101010",
        "The colour of text drawn on an accent colour.",
    ),
    s_colour(
        "ui.accent",
        "#4fc3f7",
        "The one accent colour: selection, active tab, focus.",
    ),
    // ── terminal ─────────────────────────────────────────────────────────────
    s(
        "terminal.font_family",
        "Consolas",
        "The terminal's font. Only fixed-width fonts can be used; when empty, JetBrains Mono, which comes with the program.",
    ),
    s(
        "terminal.font_fallback",
        "",
        "Fonts used for characters the terminal font does not have, separated by commas. When empty, the program chooses.",
    ),
    f(
        "terminal.font_size",
        "9.75",
        Some(4.0),
        Some(96.0),
        "The terminal's font size, in points.",
    ),
    f(
        "terminal.px_per_pt",
        "1.3333333",
        Some(0.5),
        Some(8.0),
        "Device pixels per point (96/72 at 100% scale).",
    ),
    f(
        "terminal.atlas_dim",
        "2048",
        Some(256.0),
        Some(8192.0),
        "Glyph atlas edge in pixels; the texture is dim² R8.",
    ),
    f(
        "terminal.line_height",
        "1.13",
        Some(0.8),
        Some(3.0),
        "The height of a row, as a multiple of the font's size.",
    ),
    b("terminal.font_ligatures", "false", "Join character pairs such as \"->\" and \"==\" into one symbol when the font supports it."),
    f(
        "terminal.cell_aspect_ratio",
        "1.0",
        Some(0.3),
        Some(4.0),
        "Cell width/height ratio; a multiplier on the face's own advance, so 1.0 \
         leaves no space between two glyphs.",
    ),
    i(
        "terminal.padding_px",
        "6",
        Some(0.0),
        Some(64.0),
        "The margin around the grid, on all four sides; the first character stops \
         touching the tab bar.",
    ),
    // The number of **horizontal phases** the terminal grid uses for subpixel
    // positioning: 1 is today's whole-pixel behaviour (every glyph key
    // byte-identical to the one before this key existed), and 4 is the default
    // because a cell whose origin lands on a fraction of a pixel is drawn at the
    // nearest quarter of a pixel rather than rounded to the next whole one.
    //
    // The **chrome** is not affected: its labels stay on whole pixels, because a
    // label's neighbours are other letters in the same atlas and a fractional
    // quad there reads a texel of the neighbouring glyph (the `PRQD` defect).
    i(
        "terminal.subpixel_steps",
        "4",
        Some(1.0),
        Some(8.0),
        "How many horizontal phases the terminal grid uses for subpixel \
         positioning; 1 keeps every glyph on a whole pixel.",
    ),
    f(
        "terminal.fallback_advance_em",
        "0.6",
        Some(0.3),
        Some(1.0),
        "How wide a character is, as a fraction of the font size, when the face has \
         no \"0\" to measure; the value is written to the log when it is used.",
    ),
    i(
        "terminal.scrollback_lines",
        "50000",
        Some(0.0),
        Some(5000000.0),
        "How many lines of scrollback are kept in memory; 0 means as many as fit.",
    ),
    i(
        "terminal.scrollback_spill_lines",
        "200000",
        Some(0.0),
        Some(50000000.0),
        "Above this it goes to disk.",
    ),
    // The scrollback's **shape**. The three numbers and the directory are the
    // ones the history is built from, and every one of them was either
    // missing or unread at first:
    //
    // * `terminal.scrollback_lines` — how many lines the history keeps;
    // * `terminal.scrollback_spill_lines` — how many stay **in memory** (it
    //   was in the schema and read by **nothing**: the grid's limit was a
    //   constant in the code);
    // * `terminal.scrollback_hot_lines` — how many of the newest lines stay
    //   as plain rows, because those are the ones a person scrolls back to;
    // * `terminal.scrollback_block_lines` — how many lines one compressed
    //   block holds;
    // * `terminal.scrollback_spill_dir` — where the file goes.
    //
    // The defaults are the ones `emuterra-termcore` carries, and
    // `crates/emuterra-termcore/tests/scrollback_defaults.rs` reads **this
    // file** and asserts that the two agree — the same arrangement as
    // `preset_names.rs`, and for the same reason: the schema crate must not
    // depend on the terminal engine, so the numbers are written twice and
    // **checked**.
    i(
        "terminal.scrollback_hot_lines",
        "2000",
        Some(1000.0),
        Some(1000000.0),
        "How many of the newest scrollback lines stay as plain rows.",
    ),
    // How many lines may carry `OSC 133` marks. The bound is what makes the
    // feature safe against a hostile stream: a program that emits `OSC 133`
    // forever costs a bounded amount, and the oldest marks are the ones
    // that go when the bound is reached.
    //
    // The default is the one `emuterra-termcore` carries
    // (`DEFAULT_SHELL_MARKS_MAX`), and it is written down twice because the
    // schema crate must not depend on the terminal engine — the two are
    // checked against each other by a test.
    i(
        "terminal.shell_marks_max",
        "10000",
        Some(0.0),
        Some(1000000.0),
        "How many lines may carry \"OSC 133\" marks at most; 0 = no marks at all.",
    ),
    i(
        "terminal.scrollback_block_lines",
        "256",
        Some(16.0),
        Some(4096.0),
        "How many lines one compressed scrollback block holds.",
    ),
    s(
        "terminal.scrollback_spill_dir",
        "",
        "Where the scrollback file goes; empty = the state directory.",
    ),
    b(
        "terminal.scroll_on_output",
        // `true` -> `false`. The description has always said "autoscroll only if the user is
        // at the bottom", and the **default** was the opposite of it — every printed
        // character pulled a reader off the history, which is what `tail -f` makes
        // unbearable. `false` is the description; `true` is one `emt config set` away
        // for anyone who wants the old behaviour.
        "false",
        "Autoscroll only if the user is at the bottom.",
    ),
    b(
        "terminal.scroll_on_keystroke",
        // Typing is a request to see what you typed; `tail -f` arriving is not.
        "true",
        "A keystroke that reaches the shell returns the view to the bottom.",
    ),
    // When the terminal's scrollbar is drawn.
    //
    // `auto` is an **overlay** bar: on screen while the view is away from the bottom, and
    // for `terminal.scrollbar_fade_ms` after the last scroll, so a reader who has just
    // scrolled can see how much history there is and a reader who has not is not looking at
    // a 6 px stripe over the right-hand margin. `always` and `never` are the two answers a
    // person wants when the default is wrong for them.
    //
    // A **constrained enum** rather than a bool, because the three states are not "on and
    // off with a timeout": `always` is the only one of the three that ignores the clock.
    e(
        "terminal.scrollbar",
        "auto",
        &["auto", "always", "never"],
        "When the terminal's scrollbar is drawn.",
    ),
    i(
        "terminal.scrollbar_fade_ms",
        // Long enough to read where the thumb is after a wheel notch stops, short enough
        // that the bar is gone before it becomes part of the picture. 1200 ms is VTE's and
        // xterm's own answer to the same question.
        "1200",
        Some(0.0),
        Some(10000.0),
        "How long the scrollbar stays after a scroll when the scrollbar setting is \
         \"auto\"; 0 = never show it at the bottom.",
    ),
    e(
        "terminal.cursor_style",
        // `bar` -> `block`. The four styles are equal candidates in the schema.
        "block",
        &["block", "bar", "underline", "hollow"],
        "The shape of the caret.",
    ),
    b("terminal.cursor_blink", "true", "Make the cursor blink; turn it off for a steady cursor."),
    i(
        "terminal.cursor_blink_ms",
        "530",
        Some(50.0),
        Some(5000.0),
        "How long the cursor is visible before it blinks, in milliseconds.",
    ),
    b(
        "terminal.copy_on_select",
        "true",
        "Copy as soon as the selection changes.",
    ),
    b("terminal.bracketed_paste", "true", "Whether a paste is announced with the bracketed-paste markers."),
    // What a **file dropped on the terminal** does.
    //
    // `path` is the shell-like answer: the dropped paths are written into the
    // input line, quoted for the shell that reads them, with **no Enter**. The
    // old answer stays available as `upload` — the file goes into the directory
    // the shell reported and **no byte** reaches the shell — because that is
    // what the shipped release did and a person who learned it must not lose it
    // by an update.
    //
    // The Files page's panes and the SFTP sidebar upload in **both** modes:
    // there is no input line under a file list to write into.
    e(
        "terminal.drop_action",
        "path",
        &["path", "upload"],
        "What dropping a file on the terminal does: write its path, or upload it.",
    ),
    // `terminal.paste_checks` is the **list** of the checks the paste analyser
    // makes: a person can drop a check that cries wolf, and the list is the
    // only place the names live. The names are the ones the analyser knows:
    // `homograph`, `pipe_to_shell`, `invisible`, `redirect_profile`,
    // `unpack_root` and `newline`.
    l(
        "terminal.paste_checks",
        "[\"homograph\", \"pipe_to_shell\", \"invisible\", \"redirect_profile\", \"unpack_root\", \"newline\"]",
        "Which paste checks are made before a risky paste is confirmed.",
    ),
    b(
        "terminal.paste_confirm_risky",
        "true",
        "Ask before a paste the analyser found something in.",
    ),
    // Which button Enter presses in the paste question, and where the keyboard
    // starts. `cancel` (the default) is the safe answer; `paste` is for a
    // person who confirms every paste and wants Enter to do it. The order of
    // the buttons does not change.
    e(
        "terminal.paste_default_button",
        "cancel",
        &["cancel", "paste"],
        "Which button Enter presses in the paste question: Cancel or Paste.",
    ),
    b(
        "terminal.mouse_reporting",
        "true",
        "Send 1006 events to the server.",
    ),
    // `terminal.mouse_reporting` needs a **reader**: without one it is a
    // key that says "send 1006 events to the server" and nothing reads it, so a
    // program that asks for mouse reports gets none whatever the setting says. It
    // is the switch that ignores **every** mode request when it is off.
    //
    // The bypass modifier is the one key that gives the pointer **back** to the
    // window while a program is asking for the mouse: with `shift` (the default)
    // a person can still reach the window's own handling — the selection and the
    // context menu — while `vim` has the mouse. `none` means the program has the
    // mouse and the window has none of it, and the description says so, because
    // a person who cannot reach the context menu cannot open it at all.
    e(
        "terminal.mouse_bypass_modifier",
        "shift",
        &["shift", "alt", "none"],
        "The modifier key that gives the pointer back to the window while a program is \
         asking for mouse reports; \"none\" means the program keeps the mouse and the \
         window's own handling (the selection, the context menu) cannot be reached.",
    ),
    i(
        "terminal.mouse_motion_max_hz",
        "120",
        Some(1.0),
        Some(1000.0),
        "How many motion reports per second a program asking for every motion may \
         receive; the reports are also de-duplicated to the cell (to the pixel in the \
         1016 encoding), because an unthrottled 1003 stream saturates the channel.",
    ),
    // The alternate scroll wheel (xterm's mode `1007`): with it, a wheel over a
    // full-screen program that did **not** ask for the mouse sends the cursor
    // keys instead, so `less` scrolls and `vim` moves the cursor.
    b(
        "terminal.alt_scroll",
        "true",
        "A wheel over the alternate screen sends the cursor keys when the program did \
         not ask for the mouse (xterm's mode 1007).",
    ),
    // The focus reports (xterm's mode `1004`): with it, gaining and losing the
    // window's focus is reported to the program, so a program can tell that the
    // person looked away.
    b(
        "terminal.focus_reporting",
        "true",
        "Report the window's focus gained and lost to a program that asked for it \
         (xterm's mode 1004).",
    ),
    e(
        "terminal.bell",
        "visual",
        &["off", "visual", "sound", "both"],
        "What happens when the terminal bell rings.",
    ),
    s("terminal.default_shell", "", "The program a local terminal runs; empty uses $SHELL or COMSPEC."),
    b(
        "terminal.shell_login",
        "true",
        "Start the shell with the login flag.",
    ),
    // `off` starts the shell exactly as it was started before this key existed.
    //
    // The two values are the whole list, and a value that is not one of them is
    // read as the default (the schema drops an invalid enum value with a
    // warning), so `auto` and `off` are the only two answers.
    e(
        "terminal.shell_integration",
        "auto",
        &["auto", "off"],
        "Start the local shell with the shell-integration scripts (auto = yes, off = no).",
    ),
    i(
        "terminal.max_fps",
        "60",
        Some(10.0),
        Some(240.0),
        "The highest frame rate the terminal is redrawn at.",
    ),
    // A **grammar, not free text**, and that is a rule rather than a preference.
    // `no_string_setting_can_hold_a_secret` (session/tests/settings.rs) requires any
    // key whose name sounds like a secret — one ending in "key" is in that set — to
    // be a switch, a number, or a value a **rule** holds, because settings are
    // printed in `--json`, in the log and in `config list`. Free text here would
    // weaken a guard that exists to stop a password being written into a file.
    //
    // The rule is `keybinds::is_sequence`, and it is what makes the guard
    // **provable**: a sequence must hold a modifier's name or be a named key, so
    // `hunter2` is neither and is refused. The binding keys are that guard's **one**
    // named exception, and the reason is carried with them.
    //
    // The **value** is not fixed any more: the grammar holds every sequence, so a
    // person whose shell already takes `Ctrl+Q` has somewhere to move it.
    k(
        "terminal.quit_key",
        "ctrl+q",
        "The sequence that closes the window; Ctrl+C stays the program's interrupt."),
    // The second binding the application implements, and the same rule as the one
    // above: a **grammar**, because the key name ends in "key" and
    // `no_string_setting_can_hold_a_secret` requires that kind of setting to be a
    // switch, a number, or a value a rule holds. The rule is the one
    // `keybinds::is_sequence` is, and it holds **every** sequence — not one.
    //
    // `ctrl+w` is the conventional "close this tab" in a terminal, and it is a **tab**
    // rather than the window: closing the last tab is what closes the window, and that
    // falls out of the same code path rather than being a second rule.
    // How the renderer draws the SGR attributes that are **not** colours.
    f(
        "terminal.italic_slant",
        "0.18",
        Some(0.0),
        Some(0.6),
        "How far a cell's top is sheared sideways, in cells; 0 disables the slant.",
    ),
    f(
        "terminal.bold_offset_px",
        "0.6",
        Some(0.0),
        Some(4.0),
        "How far a bold glyph is drawn a second time to the right, in physical px; \
         0 disables synthetic bold.",
    ),
    f(
        "terminal.underline_offset_px",
        "0.0",
        Some(0.0),
        Some(8.0),
        "How far below the cell's bottom an underline is drawn, in physical px.",
    ),
    f(
        "terminal.decor_thickness_px",
        "1.0",
        Some(1.0),
        Some(6.0),
        "How thick a drawn rule (underline, strike, overline) is, in physical px.",
    ),
    // The surface is sRGB and coverage is blended as linear alpha, so light-on-dark
    // stems come out thinner and greyer than the face drew them; the curve is
    // applied once when a glyph is uploaded to the atlas, so it costs nothing per
    // frame.
    //
    // 1.0 and 0.0 are the **identity** — the curve then changes no byte, which is
    // what makes it safe to ship a knob before its value has been chosen.
    //
    // The range reaches **below** one, because the terminal's stems are
    // unhinted and spread over three columns where hinted ones sit in
    // two, and the way to take the fringe off a stem is a gamma below one.
    //
    // The **default** is measured, not guessed: **0.6**. The window's surface
    // is sRGB and the glyph pass blends the coverage in **linear** light,
    // which makes every anti-aliased edge pixel brighter than the browser's
    // sRGB-space blend does — so the window's text carries 25 % more ink than
    // hinted reference text at 13 px and reads heavier. A gamma of 0.6 takes the fringe
    // off and lands the window within 5 % of the reference ink (Cascadia Mono
    // +4.1 %, Consolas +0.7 %). The table is in the evidence page.
    f(
        "terminal.text_gamma",
        "0.6",
        Some(0.1),
        Some(3.0),
        "The coverage curve of the terminal's glyphs; 1.0 is the identity and \
         below 1 thins the stems.",
    ),
    // The curve's **other end**: the gamma at twice the font's size. The
    // correction the curve makes grows with the size — an unhinted stem that
    // is wider than a pixel is spread over more columns than a hinted one —
    // so the gamma falls as the glyph grows, and the two measured ends are the
    // schema's size and twice it. The renderer interpolates between them.
    f(
        "terminal.text_gamma_2x",
        "0.15",
        Some(0.1),
        Some(3.0),
        "The coverage curve's gamma at twice the font's size; the curve falls \
         between the two as the size grows.",
    ),
    // The curve for **dark text on a light background**: the same rule, the
    // other way round. The direction depends on whether the text is lighter or
    // darker than what it is drawn on, the way a rasterizer's own contrast
    // correction does, and the curve is chosen per glyph run from the
    // foreground and the background the renderer already knows.
    f(
        "terminal.text_gamma_inverted",
        "0.91",
        Some(0.1),
        Some(3.0),
        "The coverage curve's gamma for dark text on a light background.",
    ),
    f(
        "terminal.text_gamma_inverted_2x",
        "1.9",
        Some(0.1),
        Some(3.0),
        "The coverage curve's gamma at twice the font's size, for dark text on a \
         light background.",
    ),
    f(
        "terminal.text_contrast",
        "0.0",
        Some(0.0),
        Some(1.0),
        "How much the coverage curve lifts its middle without moving either end.",
    ),
    k(
        "terminal.close_tab_key",
        // The help window prints **this setting's** value, so it cannot name a key
        // the window does not use.
        //
        // The combinations for copy and paste must be separate
        // from `Ctrl+C`/`Ctrl+V`", and the same argument applies to `Ctrl+W`.
        "ctrl+shift+w",
        "The sequence that closes the active tab (and the window when it was the last \
         one); \"ctrl+w\" is readline's backward-kill-word, so it is not the default."),
    i(
        "terminal.max_sequence_len",
        "4096",
        Some(256.0),
        Some(1048576.0),
        "Anti-DoS limit for ESC/DCS.",
    ),
    // The other two — `terminal.focus_reporting` and
    // `terminal.sync_output_timeout_ms` — belong with the code that **reads** them
    // (the window's focus routing and the synchronised output), because a key in
    // the schema that nothing reads is a setting that does nothing.
    // synchronised-output work reads it, and the key sits below the other two.
    b(
        "terminal.grapheme_clustering",
        "true",
        "The terminal does grapheme cluster processing (mode 2027) and says so when a program asks.",
    ),
    // The **synchronised output** hold (DEC mode `2026`). The mode is
    // set and reset by the program, and the hold is the frame the terminal
    // keeps meanwhile, so a full-screen redraw does not flicker. The number
    // is the safety timeout: a program that sets the mode and never resets
    // it must not freeze the window for ever. The default is the number
    // `emuterra-termcore` carries
    // (`DEFAULT_SYNC_OUTPUT_TIMEOUT_MS`), and the two are **checked** against
    // each other (`crates/emuterra-termcore/tests/modes.rs`).
    i(
        "terminal.sync_output_timeout_ms",
        "150",
        Some(0.0),
        Some(60000.0),
        "How long the terminal holds the frame while a program asks for synchronised output (DEC mode 2026), in milliseconds; 0 means it holds the frame until the program resets the mode.",
    ),
    // What a program may do with the palette.
    //
    // An **enum** and not a boolean, because the three answers are three
    // different decisions: `set` lets a program repaint the terminal (which is
    // what a terminal has always done, and what a program that draws a status
    // bar expects), `query` lets it **ask** — the way a program finds out
    // whether it is on a dark background — and changes nothing, and `off`
    // says nothing at all.
    //
    // The middle one is the point: a program that can set the default
    // background can make the text unreadable on purpose, and a person
    // connecting to somebody else's machine may want the answer without the
    // power.
    e(
        "terminal.osc_colors",
        "set",
        &["off", "query", "set"],
        "What a program may do with the palette: set it, only answer questions about it, \
         or nothing at all.",
    ),
    // The two things a program says about **where** it is.
    //
    // `OSC 8` makes a program's text a link, and `OSC 7` says which directory
    // the program is in. Both come from the **remote end**, so both have a
    // switch: a person who connects to a machine they do not trust can turn
    // them off without turning off the terminal.
    b(
        "terminal.hyperlinks",
        "true",
        "Follow the links a program opens (OSC 8); false reads the sequence and ignores it.",
    ),
    i(
        "terminal.hyperlink_table_max",
        "4096",
        Some(16.0),
        Some(1048576.0),
        "How many links the session keeps at once; the oldest goes when the table is full.",
    ),
    b(
        "terminal.cwd_tracking",
        "true",
        "Track the working directory a program reports (OSC 7); the quiet status line does not display the path.",
    ),
    i(
        "terminal.osc52_max_bytes",
        "102400",
        Some(0.0),
        Some(10485760.0),
        "Clipboard limit via OSC 52.",
    ),
    b(
        "terminal.osc52_require_confirm",
        "true",
        "Ask before importing from the server.",
    ),
    // It is a key of its own
    // because a **read** of the local clipboard is a **leak** of it to the
    // server: there is no confirmation path for a read (the server would
    // get the text before anybody could say no), so the only safe default
    // is to refuse — and a person who wants it has to say so.
    b(
        "terminal.osc52_allow_read",
        "false",
        "Let the server read the clipboard (OSC 52); false refuses every read.",
    ),
    i(
        "terminal.copy_max_bytes",
        "10485760",
        Some(0.0),
        Some(1073741824.0),
        "How much is copied without asking.",
    ),
    b("terminal.reflow", "true", "Whether the text is laid out again when the window changes size."),
    i(
        "terminal.reflow_budget_ms",
        "8",
        Some(0.0),
        Some(200.0),
        "How much reflow per frame.",
    ),
    // `terminal.url_hover`, <!-- named-keys: absent --> `terminal.url_open_on_click` and
    // `terminal.url_mod`. <!-- named-keys: absent --> The first two said what the new
    // `terminal.url_underline` and `terminal.url_open_modifier` say, and the third offered a
    // `plain` value — "a URL opens on a plain click" — which is **wrong**: a plain click in a
    // terminal is a selection. All three were unread, and a setting that says one thing while
    // another says another is two sources of the same truth. It said "characters that separate a
    // word", and read literally that makes a double click on `web-1.example.com` select `web` — the
    // very thing the key exists to prevent. Every terminal that has such a setting (xterm's
    // `charClass`, iTerm2's "characters considered part of a word") uses it to **join**, so the
    // characters named here are the ones that are **part of** a word.
    //
    // The value is unchanged, so no person's behaviour changes: the key was
    // read by no product code yet.
    s(
        "terminal.double_click_word_chars",
        "/.-_:=@",
        "Characters that are part of a word (a double click selects them with it).",
    ),
    // The default is `stream` — a run of text — because xterm, PuTTY and
    // Windows Terminal all drag a stream and use `Alt` for a rectangle, and
    // `Alt` always gives the other mode.
    e(
        "terminal.selection_drag",
        "stream",
        &["stream", "block"],
        "What a plain drag selects: a stream of text or a rectangle.",
    ),
    // The old text named four of them — and one of the four (`p`) is **not**
    // one of them any more: the history is read-only, so "paste before the
    // cursor" pastes into the shell.
    b(
        "terminal.copy_mode_keys",
        "true",
        "Whether the window's copy mode (vi's keys over the scrollback) is available.",
    ),
    // **The chord is ours**: the claim that `ctrl+shift+space` is Alacritty's
    // default was never verified and is dropped.
    k(
        "terminal.copy_mode_key",
        "ctrl+shift+space",
        "The sequence that enters copy mode.",
    ),
    // The **keys and defaults were already here** and `every_key_is_unique` is what said so —
    // the schema test refusing a second definition of a key is the only thing that stops "the
    // default lives in two places" from happening silently. What was missing was not the
    // setting but the two guarantees that make a mouse-only person able to use the thing at
    // all, and those belong where a person reads them:
    e(
        "terminal.right_click_action",
        "paste",
        &["paste", "menu", "none"],
        "Ctrl+right always opens the menu and Shift+right always pastes, whatever this says.",
    ),
    e(
        "terminal.middle_click",
        "paste",
        &["paste", "copy", "none"],
        "Alt+middle ALWAYS copies, whatever this says.",
    ),
    i(
        "terminal.wheel_lines",
        "3",
        Some(1.0),
        Some(50.0),
        "Lines per notch step; Ctrl+wheel zooms the part of the window clicked last and \
         Shift+wheel scrolls a page instead, and neither uses this.",
    ),
    f(
        "terminal.wheel_multiplier",
        "1.0",
        Some(0.1),
        Some(10.0),
        "Scroll speed multiplier; 2.0 is a page per notch. Not used by Ctrl+wheel or \
         Shift+wheel either.",
    ),
    f(
        "terminal.font_zoom_step",
        "1.1",
        Some(1.01),
        Some(4.0),
        "The factor one Ctrl+wheel notch multiplies the font or the interface by; Out divides \
         by it, so the same factor serves both directions and they cannot disagree.",
    ),
    f(
        "terminal.min_font_size",
        "8.0",
        Some(4.0),
        Some(96.0),
        "The smallest font Ctrl+wheel may reach, in the same unit as the terminal's \
         font size.",
    ),
    f(
        "terminal.max_font_size",
        "48.0",
        Some(4.0),
        Some(96.0),
        "The largest font Ctrl+wheel may reach.",
    ),
    // A person whose shell already takes `Ctrl+plus` has **every** sequence to move to.
    //
    // `ctrl+plus` and `ctrl+shift+plus` are **two spellings of one press**: on a US layout `+`
    // is `Shift`+`=`, and `parse_binding` answers both, so the window zooms either way.
    k(
        "terminal.zoom_in_key",
        "ctrl+plus",
        "The sequence that makes the part of the window clicked last one step bigger: the terminal's font size when the terminal was clicked, the whole interface's scale when anything else was."),
    k(
        "terminal.zoom_out_key",
        "ctrl+minus",
        "The sequence that makes the part of the window clicked last one step smaller: the font when the terminal was clicked, the interface otherwise."),
    k(
        "terminal.zoom_reset_key",
        "ctrl+0",
        "The sequence that returns the part of the window clicked last to its setting — \
         the terminal's font size when the terminal was clicked, the interface's scale \
         otherwise."),
    // `terminal.` and not `ui.` because both cut a **pane of a session**, and every other binding
    // that acts on the terminal rather than the window lives here; `ui.zoom_*` <!-- named-keys:
    // absent --> would have been the split's own spelling and the two would have been a question
    // for the next reader. A **grammar** and not a list of values — the reason `ui.search_key`
    // above is one. A person whose shell already takes `Ctrl+Shift+E` has **every** sequence to
    // move to.
    k(
        "terminal.split_vertical_key",
        "ctrl+shift+e",
        "The sequence that cuts the active pane side by side; the cut is refused when \
         either half would be under the minimum number of columns."),
    k(
        "terminal.split_horizontal_key",
        "ctrl+shift+o",
        "The sequence that cuts the active pane into two stacked halves; the cut is \
         refused when either half would be under the minimum number of rows."),
    // `terminal.` and not `ui.` for the reason the two split chords are: it acts on the
    // panes of sessions, not on the chrome.
    //
    // **The flag is not a key.** The value is a **grammar** and not a list: a person whose shell
    // already takes `Ctrl+Shift+B` has **every** sequence to move to.
    k(
        "terminal.broadcast_key",
        "ctrl+shift+b",
        "The sequence that toggles input broadcast. MultiExec also sends terminal keys, including Ctrl+C, to every selected tile."),
    // A **grammar** and not a list of values — the reason `terminal.broadcast_key` above
    // is one. A person whose shell already takes `Ctrl+Shift+T` has **every** sequence
    // to move to.
    k(
        "terminal.new_tab_key",
        "ctrl+shift+t",
        "The sequence that opens a new tab, as the + button does."),
    // `Ctrl+Tab` and `Ctrl+Shift+Tab` are **not** bare function keys, and the rule
    // is about bare function keys: a program that wants `F1`–`F10` keeps them, and
    // the two chords here are ones no terminal program claims.
    k(
        "terminal.next_tab_key",
        "ctrl+tab",
        "The sequence that moves to the next tab, wrapping round."),
    k(
        "terminal.prev_tab_key",
        "ctrl+shift+tab",
        "The sequence that moves to the previous tab, wrapping round."),
    // `ctrl+alt+right` / `ctrl+alt+left` for the cycle and `ctrl+shift+right` /
    // `ctrl+shift+left` for the swap. The **cycle's** pair is the one a desktop
    // may already have taken (GNOME binds `Ctrl+Alt+Arrow` to "switch
    // workspace" on some versions) — which is why the key is a **setting** and
    // not a chord written into the window: a person whose desktop has it can
    // move it, and the grammar gives them every sequence to move it to.
    //
    // A **grammar** and not a list of values, for the reason
    // `terminal.next_tab_key` above is one.
    k(
        "terminal.next_pane_key",
        "ctrl+alt+right",
        "The sequence that moves the focus to the next pane of the tab, in reading order."),
    k(
        "terminal.prev_pane_key",
        "ctrl+alt+left",
        "The sequence that moves the focus to the previous pane of the tab, in reading order."),
    k(
        "terminal.swap_pane_next_key",
        "ctrl+shift+right",
        "The sequence that exchanges the focused pane with the next one, in reading order."),
    k(
        "terminal.swap_pane_prev_key",
        "ctrl+shift+left",
        "The sequence that exchanges the focused pane with the previous one, in reading order."),
    // **New window**: `Ctrl+Shift+N` is the SFTP pane's *new folder* too, but that
    // is the browser's own key and acts only while the browser has the keyboard.
    k(
        "terminal.new_window_key",
        "ctrl+shift+n",
        "The sequence that opens a new window of this process with a fresh local shell."),
    // The chord moves the **focused pane** into a **new window of this process**,
    // with its session and its scrollback intact — it does not restart the
    // program behind it, and it does not leave the process.
    //
    // A **setting** and not a chord written into the window, for the reason the
    // four pane chords above are: the chord is a person's to move.
    k(
        "terminal.detach_pane_key",
        "ctrl+shift+d",
        "The sequence that moves the focused pane into a new window of this process, with its session running."),
    // **The same chord the menu prints**, so the menu's row and the key are one
    // feature: `crates/emuterra-ui`'s chord sweep compares what a printed chord
    // reaches with the feature the row is, and a row that printed a chord bound to
    // another feature is the defect that sweep exists to find.
    k(
        "terminal.paste_key",
        "ctrl+shift+v",
        "The sequence that pastes the clipboard into the active terminal."),
    // **The same chord the menu prints**, for the reason the paste key's own
    // comment gives: the menu's row and the key are one feature, and the
    // chord sweep (`crates/emuterra-ui`'s `menu_chord_conflicts`) compares
    // what a printed chord reaches with the feature the row is.
    k(
        "terminal.copy_key",
        "ctrl+shift+c",
        "The sequence that copies the selection to the clipboard."),
    // **The same chord the menu prints**, for the reason the copy key's own
    // comment gives: the menu's row and the key are one feature, and the chord
    // sweep (`crates/emuterra-ui`'s `menu_chord_conflicts`) compares what a
    // printed chord reaches with the feature the row is.
    k(
        "terminal.select_all_key",
        "ctrl+shift+a",
        "The sequence that selects the whole history and the whole screen."),
    k(
        "terminal.select_to_line_start_key",
        "ctrl+shift+home",
        "The sequence that selects from the cursor to the start of its line."),
    k(
        "terminal.select_to_line_end_key",
        "ctrl+shift+end",
        "The sequence that selects from the cursor to the end of its line."),
    // The two tables name **one feature** in two words — `plan_consistency`'s
    // `SAME_FEATURE_ACROSS_TABLES` says so — and this key is the chord both of
    // them print, so the toolbar's *View* button and the menu's row are one
    // thing.
    k(
        "terminal.clear_scrollback_key",
        "ctrl+shift+l",
        "The sequence that clears the scrollback; the screen stays."),
    // They are **bindings** and not fixed chords, for the reason every other
    // chord is: a person whose program already takes `Alt+Up` (or `F3`) needs
    // somewhere to move it to.
    //
    // `Alt+Up` and `Alt+Down` are the **prompt jumps**: they move the view from
    // one prompt to the next, and they are taken **only** when there is a prompt
    // to go to — otherwise the key belongs to the program.
    k(
        "terminal.prev_prompt_key",
        "alt+up",
        "The sequence that moves the view to the previous prompt."),
    k(
        "terminal.next_prompt_key",
        "alt+down",
        "The sequence that moves the view to the next prompt."),
    // It puts the command **back** on the line and never runs it, and it never
    // sends a line ending.
    k(
        "terminal.rerun_key",
        "f3",
        "The sequence that puts the last command back on the line, without running it."),
    // The row marks the **cursor's line** in the window and sends
    // **nothing**.
    k(
        "terminal.mark_prompt_key",
        "ctrl+shift+m",
        "The sequence that marks the cursor's line as a prompt, and sends nothing."),
    i(
        "terminal.clipboard_timeout_ms",
        "500",
        Some(10.0),
        Some(60000.0),
        "How long a clipboard read waits for the program that owns it before giving up, in milliseconds.",
    ),
    // "If the user copied the password from the password prompt (a small `show` toggle) → we clear
    // the clipboard after 60 s".
    i(
        "terminal.clipboard_clear_s",
        "60",
        Some(1.0),
        Some(600.0),
        "How long a password copied from the host panel stays on the clipboard before it is cleared.",
    ),
    e(
        "terminal.underlines",
        "distinct",
        &["none", "distinct", "all"],
        "Which underlines the terminal draws: \"none\", \"distinct\" (only underlines that differ from links) or \"all\".",
    ),
    b("terminal.url_detection", "true", "Whether a URL in the output is made clickable."),
    // The terminal's palette is its **own** key and its own table: sixteen ANSI
    // indices a remote program chose are nothing like the chrome's twenty semantic
    // roles, and `ui.theme` must stay a switch for one decision. Same `const fn`
    // over the table as `ui.theme`, for the same reason: the enum cannot be
    // assembled at run time inside a `const`, and a second list of names is a second
    // thing to forget.
    e(
        "terminal.palette",
        crate::themes::DEFAULT_PALETTE,
        crate::themes::ALL_PALETTE_NAMES,
        "The terminal's sixteen ANSI colours, its text, background and cursor; drawn \
         from the window's own theme table.",
    ),
    // The three colours the palette already owns are **overrides**, not defaults:
    // empty means "whatever `terminal.palette` says", so the value lives in exactly
    // one place and a second palette would change all three. Writing `#1E1E1E`
    // here instead would be a copy of `themes.rs`'s own `CLASSIC_DARK.bg`, and
    // `tests/schema_defaults_are_not_copied.rs` exists because that class of drift
    // has already happened nine times.
    s_colour(
        "terminal.foreground",
        "",
        "Colour of ordinary text. When empty, the colour of the terminal's palette.",
    ),
    s_colour(
        "terminal.background",
        "",
        "Colour behind the text. When empty, the colour of the terminal's palette.",
    ),
    s_colour(
        "terminal.cursor_color",
        "",
        "Colour of the cursor. When empty, the colour of the terminal's palette.",
    ),
    s_colour("terminal.selection_color", "#3a5fcd", "Background colour of selected text, as #rrggbb; empty uses the theme's colour."),
    s_colour(
        "terminal.search_current",
        "#ffd166",
        "Currently found search position.",
    ),
    // The colour of **the other** matches — the ones that are on the screen but are
    // not the one the view is on.
    //
    // A second key and not a variant of `terminal.search_current`: the current match
    // is the one a person is **on**, and the others are the ones they can **go to**.
    // Drawing them in one colour would leave a person who found three hits with no
    // way to see that the other two are there.
    //
    // The text over both is the terminal's **own background**: the two are light
    // colours, and the text on them has to be readable.
    s_colour(
        "terminal.search_match",
        "#b38f00",
        "How the other matches of a search are shown.",
    ),
    b("terminal.dim_bold", "true", "How a dimmed bold character is drawn."),
    b(
        "terminal.bold_is_bright",
        "true",
        "SGR 1 on a colour 0-7 uses the bright column of the palette.",
    ),
    // The defaults are written here rather than left to
    // `HighlightOptions::default` in termcore because the schema is the side that
    // is validated, listed and documented, and two places holding the same three
    // booleans is two places to change one of them.
    //
    // **The three switches are not the highlighting itself.** The definition a
    // terminal uses is `terminal.syntax`, below; these three say *how* it is
    // applied.
    b(
        "terminal.syntax_on_alt_screen",
        "false",
        "Highlight a full-screen program (vim, htop, less), which draws the alternate screen.",
    ),
    b(
        "terminal.syntax_overrides_colors",
        "false",
        "Repaint cells the program coloured itself (ls --color, git diff, grep --color).",
    ),
    b(
        "terminal.syntax_skip_first_line",
        "true",
        "Do not highlight the first visible line, so the prompt is not repainted under you.",
    ),
    // **The definition a terminal uses**, and the key that turns the whole feature on.
    //
    // The list is [`SYNTAX_NAMES`] — `none` and the five built-in presets — and
    // it is **not** read out of `emuterra-termcore` (see the constant's own
    // comment: the dependency direction does not allow it, and the CLI's binary
    // budget is the reason). `crates/emuterra-termcore/tests/preset_names.rs`
    // checks the two lists against each other.
    e(
        "terminal.syntax",
        DEFAULT_SYNTAX,
        &SYNTAX_NAMES,
        "The syntax highlighting definition a terminal uses; \"none\" turns it off, and a \
         bookmark's own \"syntax\" overrides this for the session it opens.",
    ),
    // The **URL** rules.
    //
    // `url_underline` is the **Underline slot**: the highlighter's own slot
    // carries the URLs and the renderer draws the slot as an underline, so
    // turning this off removes the underline and nothing else. A definition
    // that puts something else in the Underline slot loses that too, and the
    // key's description says so.
    b(
        "terminal.url_underline",
        "true",
        "Underline the URLs the highlighting finds (the Underline slot; a definition that \
         puts something else in that slot loses that as well).",
    ),
    // **`none` means \"never\", not \"no modifier\".** A plain click in a
    // terminal is a **selection**, and a terminal that opened a URL when
    // somebody clicked to select a word would be a terminal that fights the
    // person using it. So the two values are `ctrl` and `none`, and `none` is
    // the safe one.
    e(
        "terminal.url_open_modifier",
        "ctrl",
        &URL_OPEN_MODIFIERS,
        "The modifier a URL needs to be opened by a click: \"ctrl\", or \"none\" — which means \
         a URL is never opened, because a plain click is a selection.",
    ),
    // **Whether a `file:` link in the terminal may be opened**. Off: remote
    // output could otherwise launch a local file with one click, and for an SSH
    // tab the path would mean a *local* path.
    b(
        "terminal.url_allow_file",
        "false",
        "Whether a click on a file: link in the terminal may open that file on this machine; off by default, because remote output can name any local path.",
    ),
];
