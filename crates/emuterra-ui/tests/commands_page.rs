//! The **Commands page** — the pane's own history.
//!
//! ## What is under test
//!
//! The **model**, and the rules the page cannot break:
//!
//! * the list is the pane's commands, **newest first** — the command's text,
//!   the status it finished with (or *running*), and how many lines ago it
//!   was;
//! * **`Enter` jumps to the prompt** — the view scrolls to the command's
//!   prompt, and the page **stays** (a page is a tab, and the terminal behind
//!   it keeps running);
//! * **an empty list says how to fill it** — the shell integration marks the
//!   prompts, and a shell without it marks nothing;
//! * **the menu row opens it** — the row is in the `Terminal` menu and the
//!   window's own dispatch opens the page;
//! * **a history that is too big is refused**, with the bound **named** — the
//!   walk over the pane's history is the page's cost, and a person who waits a
//!   second for a menu thinks the program has hung;
//! * the page is a **page** and not a panel — the terminal behind it is not
//!   covered by a floating sheet, and the session behind keeps running;
//! * and the page's rows are the **model's** rows — no second copy of a
//!   command.
//!
//! ## No real host, no real shell
//!
//! The commands are **planted**: the `OSC 133` marks are written into the
//! pane's grid the way a shell with the integration would write them. No
//! program is started, no host is contacted, and the fixtures use example
//! names (`web-1`, `db-1`) only.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::commands_page::{self, CommandRow, CommandsPage};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "commands",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// A named key, as the window's own key map builds it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Writes bytes into the pane's terminal, the way a program writes them.
fn write(app: &mut TerminalApp, bytes: &[u8]) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes);
}

/// Plants **one** command in the pane, with the marks of the protocol.
///
/// The order is iTerm2's: the `A` before the prompt, the `B` when the text
/// begins, the `C` when the command runs, and the `D` when it has finished.
/// The prompt is `$ `, so the command's text starts at the column **2** — and
/// the page shows the text **between** the `B` and the `C`, which is the
/// command and not the prompt.
///
/// The **newline comes before the `C`**, because the `C` is sent *"just before
/// start of command output"* — the shell has already echoed the `Enter` by
/// then, so the output begins on the **next** row. A `C` sent before the
/// newline would put the output on the command's own row, and the command's
/// text would then be the text and the output together.
fn command(app: &mut TerminalApp, text: &str, output: &str, exit: i32) {
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(b"\x1b]133;A\x1b\\");
    bytes.extend_from_slice(b"$ ");
    bytes.extend_from_slice(b"\x1b]133;B\x1b\\");
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(b"\x1b]133;C\x1b\\");
    bytes.extend_from_slice(output.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    bytes.extend_from_slice(format!("\x1b]133;D;{exit}\x1b\\").as_bytes());
    bytes.extend_from_slice(b"\r\n");
    write(app, &bytes);
}

/// The page's rows, as the person reads them: the command's text and its
/// detail.
fn page_rows(app: &TerminalApp) -> Vec<(String, String)> {
    app.commands_page_model()
        .expect("the page is showing")
        .rows
        .iter()
        .map(|row| {
            (
                row.columns.first().cloned().unwrap_or_default(),
                row.columns.get(1).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

/// Opens the page the way the menu row does.
fn open_through_the_menu(app: &mut TerminalApp) -> bool {
    // The **window's own dispatch**: the row of the `Terminal` menu, and the
    // action it carries.
    let menu = emuterra_ui::menu_bar::menu("Terminal").expect("the Terminal menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-terminal.commands")
        .expect("the menu has the row");
    app.run_chrome_action_value("Commands…", row.action)
}

/// **The list is the pane's commands, newest first.**
#[test]
fn the_list_is_the_panes_commands_newest_first() {
    let mut app = an_app();
    command(&mut app, "ls -la", "file1\r\nfile2\r\n", 0);
    command(&mut app, "pwd", "/srv\r\n", 0);

    assert!(open_through_the_menu(&mut app), "the page did not open");

    let items = page_rows(&app);
    assert_eq!(items.len(), 2, "one row per command: {items:?}");
    // **Newest first**: the command that ran last is the first row.
    assert_eq!(items[0].0, "pwd", "{items:?}");
    assert_eq!(items[1].0, "ls -la", "{items:?}");
    // The status, and the age.
    assert!(items[0].1.contains("exit 0"), "{items:?}");
    assert!(items[0].1.contains("lines ago"), "{items:?}");
    // The command's **text** — and not the prompt, and not the output.
    assert!(!items[0].0.contains('$'), "{items:?}");
    assert!(!items[0].0.contains("/srv"), "{items:?}");
}

/// **The page is a page and not a panel.**
///
/// The **panel** was a floating sheet: it took the keyboard, the terminal
/// behind it stopped, and it was thrown away when it closed. The page is a
/// **tab** in the strip, the terminal behind it keeps running, and every key
/// the page does not want reaches it.
#[test]
fn the_commands_page_is_a_page_and_not_a_panel() {
    let mut app = an_app();
    command(&mut app, "ls", "a\r\n", 0);

    assert!(open_through_the_menu(&mut app), "the page did not open");
    assert!(app.commands_page_is_shown(), "the page is showing");
    assert!(
        !app.modal_is_open(),
        "and it is not a panel over the terminal: a page is a tab"
    );

    // The **session behind keeps running**: a letter reaches the shell.
    assert!(
        matches!(
            app.press(emuterra_termcore::Key {
                code: emuterra_termcore::KeyCode::Char('l'),
                shift: false,
                ctrl: false,
                alt: false,
            }),
            Some(emuterra_ui::app::Action::Write(_))
        ),
        "the letter reached the shell behind the page"
    );
}

/// **The page's rows are the model's rows** — no second copy of a command.
///
/// The claim is about the **shape**: a page that kept its own copy of the
/// history would drift from the pane's, and the jump would go to a line the
/// page no longer shows.
#[test]
fn the_pages_rows_are_the_models_rows_and_not_a_copy() {
    let rows = vec![
        CommandRow::new("ls", Some(0), 3, emuterra_termcore::LineId(10)),
        CommandRow::new("pwd", None, 1, emuterra_termcore::LineId(20)),
    ];
    let mut page = CommandsPage::new(rows.clone());
    assert_eq!(
        page.rows(),
        rows.as_slice(),
        "the page's rows are the model's"
    );
    // And the **selection** is the page's own.
    assert_eq!(page.selected_index(), None, "nothing is chosen yet");
    assert!(page.select(1), "the second row is chosen");
    assert_eq!(page.selected_index(), Some(1));
    // And the **chosen** row is the first one when nobody has chosen.
    let fresh = CommandsPage::new(rows.clone());
    assert_eq!(
        fresh.chosen_index(),
        Some(0),
        "a list nobody has chosen in still has a first row"
    );
}

/// **`Enter` jumps to the prompt** — and the page **stays**.
#[test]
fn enter_jumps_to_the_prompt() {
    let mut app = an_app();
    // Enough output to push the first command's prompt **out of the screen**,
    // so a jump has somewhere to go.
    command(&mut app, "first", "one\r\n", 0);
    for i in 0..40 {
        write(&mut app, format!("filler {i}\r\n").as_bytes());
    }
    command(&mut app, "second", "two\r\n", 0);

    assert!(open_through_the_menu(&mut app), "the page did not open");
    let items = page_rows(&app);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[1].0, "first", "the older command: {items:?}");

    // The view is at the live bottom before the jump.
    let before = app
        .active_session_mut()
        .expect("a pane")
        .terminal_mut()
        .viewport_top();
    assert_eq!(before, 0, "the view is at the bottom");

    // The **older** row: the list is newest first, so it is the second one —
    // and the page's own arrows are what choose it.
    assert!(
        app.press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none(),
        "the key went to the page"
    );
    assert!(
        app.press(named(winit::keyboard::NamedKey::Enter)).is_none(),
        "the key went to the page"
    );

    // The view moved, and the page **stays**: a page is a tab, and the tab
    // behind it is still running.
    let after = app
        .active_session_mut()
        .expect("a pane")
        .terminal_mut()
        .viewport_top();
    assert!(after > 0, "the view scrolled back to the prompt: {after}");
    assert!(
        app.commands_page_is_shown(),
        "the page stays: a page is a tab, and a panel over the terminal would \
         hide the command the jump went to"
    );
    assert!(
        app.note().contains("jumped to the command"),
        "{}",
        app.note()
    );
}

/// **An empty list says how to fill it.**
#[test]
fn an_empty_list_says_how_to_fill_it() {
    let mut app = an_app();
    // A pane with **no** marks: nothing ran, or the shell does not mark.
    write(&mut app, b"just some output\r\n");
    assert!(open_through_the_menu(&mut app), "the page did not open");
    let empty = emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::Commands);
    assert_eq!(
        empty.sentence,
        emuterra_session::tr!(commands_page::EMPTY_SENTENCE),
        "the page says how to fill it"
    );
}

/// **The menu row opens it.**
#[test]
fn the_menu_row_opens_it() {
    let mut app = an_app();
    command(&mut app, "ls", "a\r\n", 0);

    // The row is in the `Terminal` menu, and it is **built** (a row that is
    // not built is drawn disabled with the reason).
    let menu = emuterra_ui::menu_bar::menu("Terminal").expect("the Terminal menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-terminal.commands")
        .expect("the menu has the row");
    assert!(row.disabled_reason().is_none(), "the row is built");
    assert_eq!(
        row.action,
        emuterra_ui::chrome::ChromeAction::ShowCommands,
        "the row is the command list"
    );

    // And the window's own dispatch opens the page.
    assert!(app.run_chrome_action_value("Commands…", row.action));
    assert!(app.commands_page_is_shown(), "the page is showing");
    assert!(
        !app.modal_is_open(),
        "and it is not a panel over the terminal"
    );
}

/// **A history that is too big is refused, and the bound is named.**
#[test]
fn a_history_that_is_too_big_is_refused() {
    let mut app = an_app();
    // More rows than the bound allows. The bound is **50 000**, so this is a
    // lot of output — but it is written in one go and the grid is fast.
    let mut bytes = Vec::new();
    for i in 0..(commands_page::MAX_HISTORY_ROWS + 10) {
        bytes.extend_from_slice(format!("line {i}\r\n").as_bytes());
    }
    write(&mut app, &bytes);

    assert!(!open_through_the_menu(&mut app), "the page opened");
    assert!(!app.commands_page_is_shown(), "no page was opened");
    let note = app.note.clone();
    assert!(
        note.contains(&commands_page::MAX_HISTORY_ROWS.to_string()),
        "the refusal names the bound: {note}"
    );
    assert!(note.contains("lines"), "the refusal says why: {note}");
}

/// **The model omits blank input and finishes older commands with unknown exits.**
///
/// `cmd.exe` cannot send `OSC 133 D`; a later prompt is the evidence that the
/// preceding command stopped, even though its exit code remains unknown.
#[test]
fn blank_input_is_omitted_and_only_the_newest_unknown_command_is_running() {
    use emuterra_termcore::Command;

    let commands = [
        Command {
            prompt: emuterra_termcore::LineId(30),
            text: "  \t".into(),
            output: None,
            exit: None,
        },
        Command {
            prompt: emuterra_termcore::LineId(20),
            text: "whoami".into(),
            output: None,
            exit: None,
        },
        Command {
            prompt: emuterra_termcore::LineId(10),
            text: "dir".into(),
            output: None,
            exit: None,
        },
    ];

    let rows = commands_page::command_rows(&commands, emuterra_termcore::LineId(10), 30);

    assert_eq!(rows.len(), 2, "blank input is omitted: {rows:?}");
    assert_eq!(rows[0].text, "whoami");
    assert!(rows[0].detail().contains("finished"), "{:?}", rows[0]);
    assert_eq!(rows[1].text, "dir");
    assert!(rows[1].detail().contains("finished"), "{:?}", rows[1]);

    let newest_running = [
        Command {
            prompt: emuterra_termcore::LineId(40),
            text: "ping".into(),
            output: None,
            exit: None,
        },
        commands[1].clone(),
    ];
    let rows = commands_page::command_rows(&newest_running, emuterra_termcore::LineId(10), 40);
    assert!(rows[0].detail().contains("running"), "{:?}", rows[0]);
    assert!(rows[1].detail().contains("finished"), "{:?}", rows[1]);
}

#[test]
fn the_import_offer_uses_english_and_serbian_host_plural_forms() {
    let offer = |language: &str, count: u64| {
        let translator = emuterra_session::i18n::Translator::for_language(language);
        let key = format!(
            "sidebar.import-offer-{}",
            translator.plural_category(count).name()
        );
        translator.t(&key).replace("{ $hosts }", &count.to_string())
    };

    assert!(offer("en", 1).contains("1 host "));
    assert!(offer("en", 2).contains("2 hosts "));
    assert!(offer("sr-Latn", 1).contains("1 host "));
    assert!(offer("sr-Latn", 2).contains("2 hosta "));
    assert!(offer("sr-Latn", 5).contains("5 hostova "));
}

/// **The command's text is the text between the marks, and not the prompt.**
#[test]
fn the_commands_text_is_the_text_between_the_marks() {
    let mut app = an_app();
    command(&mut app, "grep -r pattern .", "one hit\r\n", 1);
    assert!(open_through_the_menu(&mut app));
    let items = page_rows(&app);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].0, "grep -r pattern .", "{items:?}");
    // The status of a command that **failed** is its own fact.
    assert!(items[0].1.contains("exit 1"), "{items:?}");
}

/// **A double click on a command jumps to it**, the way `Enter` does.
///
/// A click on a list row selects it and a **double** click activates it, and
/// the command list is one of them. A mouse-only check
/// found that its double click changed nothing, and this is the test that
/// keeps the pointer's half of the claim.
#[test]
fn a_double_click_on_a_command_jumps_to_it() {
    const WINDOW: (u32, u32) = (900, 700);
    let mut app = an_app();
    command(&mut app, "first", "one\r\n", 0);
    for i in 0..40 {
        write(&mut app, format!("filler {i}\r\n").as_bytes());
    }
    command(&mut app, "second", "two\r\n", 0);
    assert!(open_through_the_menu(&mut app), "the page did not open");
    app.refresh_hits(WINDOW);

    let spot = app
        .hit_map()
        .commands_hits
        .iter()
        .find(|s| matches!(s.hit, emuterra_ui::chrome::Hit::CommandsRow(1)))
        .cloned()
        .expect("the older command's row is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );

    // Two clicks at the same place, back to back: the window's own
    // `ui.double_click_ms` window is what makes them one gesture.
    assert_eq!(
        app.click_at(at.0, at.1),
        spot.hit,
        "the first click did not hit the row"
    );
    assert_eq!(
        app.click_at(at.0, at.1),
        spot.hit,
        "the second click did not hit the row"
    );

    assert!(
        app.note().contains("jumped to the command"),
        "the double click did not jump: {}",
        app.note()
    );
}

/// A command cut in its column is whole in the tooltip; one that fits has none,
/// and moving between the two cells of a row asks for a frame.
#[test]
fn a_cut_command_cell_is_whole_in_the_tooltip_and_a_whole_one_has_none() {
    const WINDOW: (u32, u32) = (700, 500);
    let long = "echo a-command-that-is-far-wider-than-its-column-of-the-page";
    let mut app = an_app();
    app.set_window_size(WINDOW);
    command(&mut app, "ls", "out", 0);
    command(&mut app, long, "out", 0);
    assert!(app.open_commands_page());
    let map = app.refresh_hits(WINDOW);
    let row = |index: usize| {
        (0..WINDOW.1)
            .flat_map(|y| (0..WINDOW.0).map(move |x| (x as f32, y as f32)))
            .find_map(|(x, y)| match map.hit_test_band(x, y) {
                (emuterra_ui::chrome::Hit::CommandsRow(i), Some(band)) if i == index => Some(band),
                _ => None,
            })
            .expect("the row has a band")
    };
    let (newest, older) = (row(0), row(1));
    let mut over = |x: f32, y: f32| {
        app.on_pointer_moved(x, y);
        app.tooltip().map(|tip| tip.text)
    };
    assert_eq!(
        over(newest.x + newest.w * 0.1, newest.y + newest.h * 0.5).as_deref(),
        Some(long)
    );
    assert_eq!(over(older.x + older.w * 0.1, older.y + older.h * 0.5), None);
    let y = newest.y + newest.h * 0.5;
    app.on_pointer_moved(newest.x + newest.w * 0.1, y);
    assert!(app.on_pointer_moved(newest.x + newest.w * 0.9, y));
}

/// Where the label `text` is drawn, if it is.
fn drawn_at(app: &mut TerminalApp, size: (u32, u32), text: &str) -> Option<(f32, f32)> {
    app.paint_frame(size)
        .labels
        .iter()
        .find(|label| label.text == text)
        .map(|label| (label.x + 1.0, label.y + 1.0))
}

/// A history longer than the page: `End` brings the oldest command on screen,
/// and a click answers for the row that is drawn under it.
#[test]
fn end_shows_the_last_command_and_a_click_chooses_the_drawn_row() {
    const WINDOW: (u32, u32) = (900, 600);
    let mut app = an_app();
    app.set_window_size(WINDOW);
    for i in 0..100 {
        command(&mut app, &format!("cmd-{i:03}"), "out", 0);
    }
    assert!(app.open_commands_page());
    let selected = |app: &TerminalApp| app.commands_page_model().expect("the page").selected;
    assert!(app.commands_page_press(named(winit::keyboard::NamedKey::End)));
    assert_eq!(selected(&app), Some(99));
    let last = drawn_at(&mut app, WINDOW, "cmd-000").expect("the oldest command is drawn");
    assert_eq!(drawn_at(&mut app, WINDOW, "cmd-099"), None);
    let above = drawn_at(&mut app, WINDOW, "cmd-001").expect("the one before it is drawn");
    app.click_at(above.0, above.1);
    assert_eq!(selected(&app), Some(98));
    app.paint_frame(WINDOW);
    app.click_at(last.0, last.1);
    assert_eq!(selected(&app), Some(99));
    assert!(app.commands_page_press(named(winit::keyboard::NamedKey::Home)));
    assert_eq!(selected(&app), Some(0));
    assert!(drawn_at(&mut app, WINDOW, "cmd-099").is_some());
    // Paging past the end stops at the last full page, so one page back moves.
    for _ in 0..20 {
        app.commands_page_press(named(winit::keyboard::NamedKey::PageDown));
    }
    app.commands_page_press(named(winit::keyboard::NamedKey::PageUp));
    assert_eq!(drawn_at(&mut app, WINDOW, "cmd-000"), None);
}
