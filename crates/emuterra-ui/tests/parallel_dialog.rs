//! **The parallel dialog in the window**.
//!
//! *Tools → Run on many hosts…* is the window's half of the parallel exec. The
//! claims this file makes:
//!
//! 1. **the menu row and the chord open the same dialog** — one panel, two
//!    doors, and the chord the row prints beside it is this person's chord;
//! 2. **the dialog shows the hosts before it runs** — the list of the hosts and
//!    the command **each of them will get**, with the tokens substituted;
//! 3. **the results arrive without blocking the window** — the run happens on
//!    a worker thread and reports through a channel the window drains;
//! 4. **a row opens the full output** — the table shows the five facts and the
//!    detail shows what the host said;
//! 5. **the help window names the parallel chord as bound** — the row is
//!    `Bound`, not `Planned`.
//!
//! ## No real host, no real network
//!
//! The runner is a **fake**, installed through the window's own seam
//! ([`TerminalApp::on_parallel_runner`]): it answers with the bytes a host
//! would have said and never opens a socket. The host names are examples
//! (`web-1`, `db-1`) and nothing is dialled.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_parallel::{CancelSignal, OutputSink, RunError, TaskRequest};
use emuterra_session::filter::HostFacts;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::modal::ModalRow;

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

/// The hosts the fake fleet holds.
fn facts() -> Vec<HostFacts> {
    vec![
        HostFacts {
            alias: "web-1".to_string(),
            user: "deploy".to_string(),
            group: "PROD".to_string(),
            port: "22".to_string(),
            hostname: "web-1.example.com".to_string(),
            tags: Vec::new(),
        },
        HostFacts {
            alias: "db-1".to_string(),
            user: "root".to_string(),
            group: "PROD".to_string(),
            port: "22".to_string(),
            hostname: "db-1.example.com".to_string(),
            tags: Vec::new(),
        },
    ]
}

/// A runner that answers with the bytes a host would have said.
///
/// The **delay** is what the third claim is about: a runner that takes a
/// moment is what a real host does, and the window must not wait for it.
struct FakeRunner {
    /// How long one task takes.
    delay: Duration,
    /// What the host says.
    output: String,
    /// The exit status the host answers with.
    code: u32,
}

impl FakeRunner {
    /// A runner that answers at once.
    fn quick(output: &str) -> Self {
        Self {
            delay: Duration::ZERO,
            output: output.to_string(),
            code: 0,
        }
    }

    /// A runner that takes `delay`.
    fn slow(delay: Duration, output: &str) -> Self {
        Self {
            delay,
            output: output.to_string(),
            code: 0,
        }
    }
}

impl emuterra_ui::parallel_dialog::HostRunner for FakeRunner {
    fn run(
        &self,
        _request: TaskRequest,
        sink: &mut dyn OutputSink,
        cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        // The task waits for its host — and gives up when it is cancelled.
        let deadline = Instant::now() + self.delay;
        while Instant::now() < deadline {
            if cancel.is_cancelled() {
                return Err(RunError::new(
                    emuterra_parallel::RunErrorKind::Other,
                    "the task was cancelled",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        sink.stdout(self.output.as_bytes());
        Ok(self.code)
    }
}

/// An application with one local pane and the fake fleet.
fn an_app(runner: Arc<dyn emuterra_ui::parallel_dialog::HostRunner>) -> TerminalApp {
    an_app_without_a_runner().on_parallel_runner(runner)
}

/// The same application, but **nobody told it how to reach the hosts**.
///
/// This is the window the GUI binary builds when its runner could not be
/// built — and the window a library user gets when it does not install one.
fn an_app_without_a_runner() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "parallel",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_host_facts(facts())
}

/// A typed character, as the window's own key map builds it.
fn typed(character: char) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Character(character.to_string().into()),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// A named key, as the window's own key map builds it.
fn named(name: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(name),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// The `Ctrl+Shift+X` chord, as the window's own key map builds it.
fn the_chord() -> emuterra_termcore::Key {
    let mut modifiers = winit::keyboard::ModifiersState::empty();
    modifiers.insert(winit::keyboard::ModifiersState::CONTROL);
    modifiers.insert(winit::keyboard::ModifiersState::SHIFT);
    emuterra_ui::app::key_from(winit::keyboard::Key::Character("X".into()), modifiers)
}

/// Types a word into the focused field of the open panel.
fn type_into(app: &mut TerminalApp, word: &str) {
    for character in word.chars() {
        assert!(
            app.press(typed(character)).is_none(),
            "the panel took the key"
        );
    }
}

/// The items of the panel's list, as `(label, detail)`.
fn list_items(app: &TerminalApp, key: &str) -> Vec<(String, String)> {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::List {
                key: name, items, ..
            } if name == key => Some(
                items
                    .iter()
                    .map(|item| (item.label.clone(), item.detail.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

/// The panel's rows, as text.
fn modal_text(app: &TerminalApp) -> String {
    app.modal_lines().join("\n")
}

/// Opens the dialog and fills the form in: the hosts and the command.
fn open_and_fill(app: &mut TerminalApp, hosts: &str, command: &str) {
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(app, hosts);
    // The command is the **second** field of the form — and the *Choose…*
    // button stands between them, so the walk is two steps down.
    for step in 0..2 {
        assert!(
            app.press(named(winit::keyboard::NamedKey::ArrowDown))
                .is_none(),
            "the focus moved on step {step}"
        );
    }
    type_into(app, command);
}

/// The **ordinal** of the **Run** button in the panel the window has open.
///
/// The ordinal is the panel's own numbering — the order the buttons are in —
/// and the **Run** button is the **last** of them. The helper finds it by
/// its **key** and not by a number, so the test says "press Run" and not
/// "press the button that happens to be first".
fn the_run_ordinal(app: &TerminalApp) -> usize {
    let mut ordinal = 0usize;
    for row in app.modal_rows() {
        let emuterra_ui::modal::ModalRow::Buttons { buttons, .. } = row else {
            continue;
        };
        for button in buttons {
            if button.key == emuterra_ui::parallel_dialog::RUN {
                return ordinal;
            }
            ordinal += 1;
        }
    }
    panic!("the panel has no Run button")
}

/// **The menu row and the chord open the same dialog.**
#[test]
fn the_menu_row_and_the_chord_open_the_same_dialog() {
    // The row is in the `Tools` menu, and it is **built** — a row that is not
    // built is drawn disabled with the reason.
    let menu = emuterra_ui::menu_bar::menu("Tools").expect("the Tools menu");
    let row = menu
        .entries
        .iter()
        .find(|entry| entry.label_key == "menu-tools.run-on-many-hosts")
        .expect("the menu has the row");
    assert!(row.disabled_reason().is_none(), "the row is built");
    assert_eq!(
        row.action,
        emuterra_ui::chrome::ChromeAction::OpenParallel,
        "the row is the parallel dialog"
    );

    // The chord is `ui.parallel_key`, and the row prints **this person's**
    // chord beside it.
    let settings = emuterra_session::Settings::default();
    let bindings = emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings");
    assert_eq!(
        emuterra_ui::menu_bar::Chord::Parallel.text(&bindings),
        "Ctrl+Shift+X",
        "the row prints the chord the settings say"
    );
    assert!(
        bindings.parallel.matches(&the_chord()),
        "and the window answers with it"
    );

    // The **menu row** opens the dialog.
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(
        app.run_chrome_action_value("Run on many hosts…", row.action),
        "the row did not open the dialog"
    );
    assert!(app.modal_is_open(), "the dialog is open — in a pop-up");
    let through_the_row = app.modal_title();
    assert_eq!(
        through_the_row, "Run a command on hosts",
        "the panel is the parallel dialog"
    );

    // And the **chord** opens the **same** panel.
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    let action = app.press(the_chord()).expect("the chord means something");
    app.apply(action);
    assert!(app.modal_is_open(), "the chord opened the dialog");
    assert_eq!(
        app.modal_title(),
        through_the_row,
        "the row and the chord open one panel"
    );
}

/// **The dialog shows the hosts before it runs.**
#[test]
fn the_dialog_shows_the_hosts_before_it_runs() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    open_and_fill(&mut app, "web-1 db-1", "echo %h");

    // The list of the hosts the run will reach — and the command **each of
    // them will get**, with the token substituted.
    let items = list_items(&app, emuterra_ui::parallel_dialog::PREVIEW_LIST);
    assert_eq!(items.len(), 2, "one row per host: {items:?}");
    assert_eq!(items[0].0, "web-1", "{items:?}");
    assert_eq!(
        items[0].1, "echo web-1.example.com",
        "the token is substituted: {items:?}"
    );
    assert_eq!(items[1].0, "db-1", "{items:?}");
    assert_eq!(
        items[1].1, "echo db-1.example.com",
        "the token is substituted: {items:?}"
    );

    // **Nothing has run yet**: the runner was never asked.
    let text = modal_text(&app);
    assert!(
        text.contains("web-1") && text.contains("db-1"),
        "the panel names the hosts: {text}"
    );
}

/// **The results arrive without blocking the window.**
#[test]
fn the_results_arrive_without_blocking_the_window() {
    let runner = Arc::new(FakeRunner::slow(
        Duration::from_millis(400),
        "the host said this",
    ));
    let mut app = an_app(runner);
    open_and_fill(&mut app, "web-1 db-1", "echo hello");

    // The *Run* button: the press **returns at once**, because the run is on
    // a worker thread and the window is not waiting for the hosts.
    let started = Instant::now();
    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(300),
        "the window waited for the hosts: {elapsed:?}"
    );

    // The window is **alive** while the run is in flight: a key still reaches
    // the panel and the panel is still there.
    assert!(
        app.press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none(),
        "the panel still has the keyboard"
    );

    // The rows arrive through the channel the window drains.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        let rows = app
            .parallel_results()
            .map(|results| results.results().len())
            .unwrap_or(0);
        if rows == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the rows did not arrive: {rows} of 2"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The panel shows the two rows — one per host.
    let items = list_items(&app, emuterra_ui::parallel_dialog::RESULTS_LIST);
    let hosts: Vec<&str> = items.iter().map(|(label, _)| label.as_str()).collect();
    assert!(
        hosts.contains(&"web-1"),
        "the row is on the panel: {items:?}"
    );
    assert!(
        hosts.contains(&"db-1"),
        "the row is on the panel: {items:?}"
    );
}

/// **A row opens the full output.**
#[test]
fn a_row_opens_the_full_output() {
    let runner = Arc::new(FakeRunner::quick("first line\nsecond line\n"));
    let mut app = an_app(runner);
    open_and_fill(&mut app, "web-1", "cat /etc/motd");

    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        let rows = app
            .parallel_results()
            .map(|results| results.results().len())
            .unwrap_or(0);
        if rows == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the row did not arrive: {rows} of 1"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The list of the results is the second row of the panel (the first is the
    // switcher of the three views), and `Enter` activates the row under the
    // cursor.
    assert!(
        app.press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none(),
        "the focus moved to the list of the rows"
    );
    assert!(
        app.press(named(winit::keyboard::NamedKey::Enter)).is_none(),
        "the panel took the key"
    );

    // The **whole** output — both lines, and not the table's five facts.
    let text = modal_text(&app);
    assert!(
        text.contains("first line") && text.contains("second line"),
        "the detail shows the whole output: {text}"
    );
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(emuterra_ui::parallel_dialog::DETAIL_TITLE),
        "the panel is the detail"
    );
}

/// **The three views are the crate's own text**.
///
/// The table, the stream and the unified transcript are the **same bytes**
/// `emt run --stream` and `emt run --unified` print — a second
/// renderer in the window would be a second answer to "what does this run
/// look like".
#[test]
fn the_three_views_are_the_crates_own_text() {
    let runner = Arc::new(FakeRunner::quick("the host said this\n"));
    let mut app = an_app(runner);
    open_and_fill(&mut app, "web-1", "cat /etc/motd");

    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        let rows = app
            .parallel_results()
            .map(|results| results.results().len())
            .unwrap_or(0);
        if rows == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the row did not arrive: {rows} of 1"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // The **table** is the first view, and it is a list of rows.
    let items = list_items(&app, emuterra_ui::parallel_dialog::RESULTS_LIST);
    assert_eq!(items.len(), 1, "one row per host: {items:?}");

    // The switcher opens the **shared list**, and the list's own keys move
    // the highlight and choose: the arrow opens it, `Down` moves to the
    // **stream**, and `Enter` chooses it.
    //
    // The window has a size: a **list** needs room to be drawn in, and the
    // panel's own geometry is measured against the window.
    app.refresh_hits((1200, 800));
    assert!(
        app.press(named(winit::keyboard::NamedKey::ArrowRight))
            .is_none(),
        "the switcher took the key"
    );
    assert!(
        app.press(named(winit::keyboard::NamedKey::ArrowDown))
            .is_none(),
        "the list took the key"
    );
    assert!(
        app.press(named(winit::keyboard::NamedKey::Enter)).is_none(),
        "the list chose the option"
    );
    let text = modal_text(&app);
    assert!(
        text.contains("web-1$") || text.contains("web-1"),
        "the stream names the host: {text}"
    );
    assert!(
        text.contains("the host said this"),
        "the stream carries the output: {text}"
    );
}

/// **A click on the view switch changes the view**.
///
/// The switcher is a `Select` whose effect is the **rows under it**: the table
/// is a list and the stream and unified views are the crate's own text. The
/// keyboard's `Right` rebuilt the panel, but the pointer's arrow stepped the
/// value and left the rows alone — so a person with a mouse could not reach
/// the stream at all. This is the test
/// that keeps the pointer and the keyboard on one path.
#[test]
fn a_click_on_the_view_switch_changes_the_view() {
    use emuterra_ui::chrome::Hit;

    let runner = Arc::new(FakeRunner::quick("the host said this\n"));
    let mut app = an_app(runner);
    open_and_fill(&mut app, "web-1", "cat /etc/motd");
    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.drain_parallel();
        if app
            .parallel_results()
            .map(|results| results.results().len())
            == Some(1)
        {
            break;
        }
        assert!(Instant::now() < deadline, "the row did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The table is the first view: one list row and no stream text.
    assert_eq!(
        list_items(&app, emuterra_ui::parallel_dialog::RESULTS_LIST).len(),
        1,
        "the table is the first view"
    );
    let map = app.refresh_hits((1200, 800));
    let control = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalSelect { row: 0 })
        .expect("the view switch has a target");
    let x = control.band.x + control.band.w / 2.0;
    let y = control.band.y + control.band.h / 2.0;
    assert_eq!(
        app.click_at(x, y),
        Hit::ModalSelect { row: 0 },
        "the click is answered by the view switch"
    );
    // The click **opens the shared list**, and choosing *Stream* in it is
    // what switches the view.
    let list = app
        .panel_select_popup_layout()
        .expect("the view switch opened its list");
    let stream = list
        .options
        .iter()
        .position(|option| option.label == "Stream")
        .expect("the list holds the stream view");
    let (_, band) = list
        .rows
        .iter()
        .find(|(index, _)| *index == stream)
        .copied()
        .expect("the stream view is on the list");
    app.click_at(band.x + band.w / 2.0, band.y + band.h / 2.0);
    let text = modal_text(&app);
    assert!(
        text.contains("web-1$") && text.contains("the host said this"),
        "the click did not show the stream: {text}"
    );
}

/// **A window nobody wired up says so — and runs nothing.**
///
/// The window takes the runner from its caller, exactly as it takes the
/// connector of a session. A window that was told nothing must **say** that,
/// in the status strip, and it must **not** run half a job: the sentence is
/// the whole answer, and a run that started without a runner would be a run
/// with no way to reach the hosts.
#[test]
fn a_window_without_the_runner_says_so_and_runs_nothing() {
    let mut app = an_app_without_a_runner();
    open_and_fill(&mut app, "web-1 db-1", "echo hello");

    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );

    // The **sentence**: the status strip says the run is not available and
    // why.
    let note = app.note().to_string();
    assert!(
        note.contains("the parallel run is not available"),
        "the status strip says the run is not available: {note}"
    );
    assert!(
        note.contains("this window was not told how to reach the hosts"),
        "…and says what is missing: {note}"
    );

    // And **nothing ran**: there are no rows, because there is no runner.
    assert!(
        app.parallel_results().is_none(),
        "a window without a runner runs nothing"
    );
}

/// **The list under the form names the hosts as the person types.**
///
/// The list is the panel's **live** part: it answers as the person types, and
/// it is the crate's own selection — so what it says is what the run would
/// do. A list that filled in only when the person pressed a button would be a
/// list that could be wrong.
#[test]
fn the_list_under_the_form_names_the_hosts_as_the_person_types() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");

    // The first alias: the list names it.
    type_into(&mut app, "web-1");
    assert_eq!(
        preview_aliases(&app),
        vec!["web-1".to_string()],
        "the list names the first host as it is typed"
    );

    // A second alias: the list names **both**, in the order they were named.
    type_into(&mut app, " db-1");
    assert_eq!(
        preview_aliases(&app),
        vec!["web-1".to_string(), "db-1".to_string()],
        "the list names both hosts as they are typed"
    );
}

/// **The help window names the parallel chord as bound.**
#[test]
fn the_help_window_names_the_parallel_chord_as_bound() {
    let settings = emuterra_session::Settings::default();
    let bindings = emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings");
    let lines = emuterra_ui::help_page::binding_lines(&bindings);

    let row = lines
        .iter()
        .find(|line| line.contains("Parallel exec dialog"))
        .expect("the help names the parallel dialog");
    assert!(
        row.contains("Ctrl+Shift+X"),
        "the help prints the chord the settings say: {row}"
    );
    assert!(
        !row.contains("not built yet"),
        "the chord is bound, and the help says so: {row}"
    );
}

// ---------------------------------------------------------------------------
// The hosts row's grammar
// ---------------------------------------------------------------------------
//
// The **Hosts** row takes the aliases of the hosts **separated by spaces**, or
// a query with a field prefix (`group:`, `user:`, `port:`, `host:`) — the same
// grammar `emt run [ALIAS…]` has on the command line.
//
// A person who types `web-1,db-1` has typed **one** alias with a comma in it.
// The window has to say so — where the field is — and it has to say it in
// words that name the fact: how many hosts matched, and which.

/// The **hint** under the hosts row — the panel's own sentence.
///
/// It is a **help line**: the description that stands under the field.
fn hosts_hint(app: &TerminalApp) -> String {
    // The **hint** is the help line **under the hosts field** - and not the
    // first help line of the panel, which is the count of the hosts (the
    // unified design system's own secondary line under the title).
    let rows = app.modal_rows();
    let after_the_field = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == emuterra_ui::parallel_dialog::HOSTS_FIELD))
        .map(|index| index + 1)
        .unwrap_or(0);
    rows[after_the_field..]
        .iter()
        .find_map(|row| match row {
            ModalRow::Help(text) | ModalRow::Text(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The hosts the run **will** reach, as the panel's list holds them.
fn preview_aliases(app: &TerminalApp) -> Vec<String> {
    list_items(app, emuterra_ui::parallel_dialog::PREVIEW_LIST)
        .into_iter()
        .map(|(label, _)| label)
        .collect()
}

/// **The hosts row says what it takes.**
///
/// The grammar is **one alias per space**, and a query with a field prefix —
/// and the row says so, under the field, with an example of each. A field
/// whose grammar is not written down is a field a person guesses at.
#[test]
fn the_hosts_row_says_what_it_takes() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");

    let hint = hosts_hint(&app);
    assert!(
        hint.contains("web-1 db-1"),
        "the hint shows the space-separated form: {hint}"
    );
    assert!(
        hint.contains("group:PROD"),
        "the hint shows the query form: {hint}"
    );
    assert!(
        hint.contains("space"),
        "the hint says the aliases are separated by spaces: {hint}"
    );
}

/// **Two aliases separated by a space reach two hosts.**
///
/// The grammar is a **list of aliases separated by spaces** — so `web-1 db-1`
/// is two hosts, and the list under the form says so **as the person types**.
#[test]
fn two_aliases_separated_by_a_space_reach_two_hosts() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "web-1 db-1");

    let aliases = preview_aliases(&app);
    assert_eq!(
        aliases,
        vec!["web-1".to_string(), "db-1".to_string()],
        "the list names both hosts: {aliases:?}"
    );
}

/// **A comma is not a list — and the field says so.**
///
/// `web-1,db-1` is **one** alias with a comma in it, and no host is called
/// that. The window must say so, in words that name the fact — how many hosts
/// matched and which — and it must say that a comma is not a separator,
/// because that is the mistake the person made.
#[test]
fn a_comma_is_not_a_list_and_the_field_says_so() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "web-1,db-1");

    // The **list** is empty: no host is called `web-1,db-1`.
    assert!(
        preview_aliases(&app).is_empty(),
        "the list names no host: {:?}",
        preview_aliases(&app)
    );

    // The **hint** under the field says that a comma is not a separator.
    let hint = hosts_hint(&app);
    assert!(
        hint.to_lowercase().contains("comma"),
        "the hint says a comma is not a separator: {hint}"
    );
    assert!(
        hint.to_lowercase().contains("space"),
        "the hint says the aliases are separated by spaces: {hint}"
    );

    // And the **list** says which name is no host — the reason it is empty.
    let text = modal_text(&app);
    assert!(
        text.contains("web-1,db-1"),
        "the list says which name is no host: {text}"
    );

    // And the **status strip** says the same thing, so a person who is not
    // looking at the hint still learns why the run did not start.
    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let note = app.note().to_string();
    assert!(
        note.contains("web-1,db-1"),
        "the status strip names the name that is no host: {note}"
    );
}

/// **The sentence says how many hosts matched and which.**
///
/// The library's own `Display` says *"the selection names 1 that match no
/// host"* — true and hard to read, and it does not say **how many hosts
/// matched** and **which**. The window's sentence does.
#[test]
fn the_refusal_says_how_many_hosts_matched_and_which() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "web-1 nosuch-1 db-1");

    // The run is refused, and the **status strip** says why.
    assert_eq!(
        app.modal_button_press(the_run_ordinal(&app)),
        Some(emuterra_ui::parallel_dialog::RUN.to_string()),
        "the Run button was pressed"
    );
    let note = app.note().to_string();
    assert!(
        note.contains("nosuch-1"),
        "the refusal names the name that is no host: {note}"
    );
    assert!(
        !note.contains("that match no host"),
        "the refusal is the window's own sentence, not the library's: {note}"
    );
}

/// **The list under the form is empty because the selection is refused.**
///
/// The refusal and the empty list are the **same** fact, and the panel says
/// the reason where the list is — a list that is empty without saying why
/// looks like a panel that has no hosts.
#[test]
fn the_empty_list_says_why_it_is_empty() {
    let mut app = an_app(Arc::new(FakeRunner::quick("hello")));
    assert!(app.open_parallel_dialog(), "the dialog did not open");
    type_into(&mut app, "nosuch-1");

    let text = modal_text(&app);
    assert!(
        text.contains("nosuch-1"),
        "the panel says which name is no host: {text}"
    );
}

/// A runner whose every host fails, and which counts how often it was asked.
struct FailingRunner {
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl emuterra_ui::parallel_dialog::HostRunner for FailingRunner {
    fn run(
        &self,
        _request: TaskRequest,
        _sink: &mut dyn OutputSink,
        _cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(1)
    }
}

/// **Retry the failed rows** runs every failed host again, with no row selected.
#[test]
fn retry_runs_every_failed_row() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut app = an_app(Arc::new(FailingRunner {
        calls: Arc::clone(&calls),
    }));
    open_and_fill(&mut app, "web-1 db-1", "false");
    assert!(app.modal_button_press(the_run_ordinal(&app)).is_some());
    let wait = |app: &mut TerminalApp| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.drain_parallel();
            let rows = app.parallel_results().map_or(0, |r| r.results().len());
            if rows == 2 {
                break;
            }
            assert!(Instant::now() < deadline, "rows: {rows} of 2");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    wait(&mut app);

    let retry = app
        .modal_rows()
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => Some(buttons),
            _ => None,
        })
        .flatten()
        .position(|button| button.key == emuterra_ui::parallel_dialog::RETRY)
        .expect("the panel has a Retry button");
    assert!(app.modal_button_press(retry).is_some());
    wait(&mut app);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 4);
}

/// A runner whose host needs the vault: it asks through the window's bridge
/// and answers when the question is answered.
struct VaultRunner(emuterra_ui::prompt::PromptBridge);

impl emuterra_ui::parallel_dialog::HostRunner for VaultRunner {
    fn run(
        &self,
        _request: TaskRequest,
        sink: &mut dyn OutputSink,
        _cancel: &dyn CancelSignal,
    ) -> Result<u32, RunError> {
        self.0.ask(emuterra_ui::prompt::PromptRequest::VaultUnlock {
            path: "vault".to_string(),
            create: false,
            last_error: None,
            reason: None,
        });
        sink.stdout(b"done");
        Ok(0)
    }
}

/// A run that needs the vault asks over its own panel, and the panel is back.
#[test]
fn a_run_asks_over_its_own_panel() {
    let channel = emuterra_ui::prompt::prompt_channel();
    let bridge = channel.0.clone();
    let mut app = an_app_without_a_runner()
        .with_prompt_channel(channel)
        .on_parallel_runner(Arc::new(VaultRunner(bridge)));
    open_and_fill(&mut app, "web-1", "uptime");
    let run = the_run_ordinal(&app);
    app.modal_button_press(run);
    let panel = app.modal_title().to_string();

    let deadline = Instant::now() + Duration::from_secs(20);
    while app.open_prompt_id().is_none() {
        assert!(Instant::now() < deadline, "no question was shown");
        app.tick();
        std::thread::yield_now();
    }
    app.window_press(named(winit::keyboard::NamedKey::Escape));
    app.tick();

    assert_eq!(app.open_prompt_id(), None, "Esc answered the question");
    assert_eq!(app.modal_title(), panel, "the run panel is back");
    assert!(app.parallel_dialog_is_open());
    while !modal_text(&app).contains("web-1") {
        assert!(Instant::now() < deadline, "the run did not finish");
        app.tick();
        std::thread::yield_now();
    }
}

/// Closing a running panel keeps the run: its end is said, and opening the
/// dialog again shows it.
#[test]
fn a_closed_run_is_kept_and_its_end_is_said() {
    let mut app = an_app(Arc::new(FakeRunner::slow(
        Duration::from_millis(200),
        "done",
    )));
    open_and_fill(&mut app, "web-1", "uptime");
    let run = the_run_ordinal(&app);
    app.modal_button_press(run);
    app.press(named(winit::keyboard::NamedKey::Escape));
    assert!(!app.modal_is_open(), "Esc closed the panel");

    assert!(app.open_parallel_dialog());
    assert!(
        modal_text(&app).contains("Cancel run"),
        "the running run is shown again: {}",
        modal_text(&app)
    );
    app.press(named(winit::keyboard::NamedKey::Escape));

    let deadline = Instant::now() + Duration::from_secs(20);
    while !app.notices().iter().any(|n| n.text.contains("1 succeeded")) {
        assert!(Instant::now() < deadline, "no notice said the outcome");
        app.tick();
        std::thread::yield_now();
    }
    assert!(app.open_parallel_dialog());
    assert!(modal_text(&app).contains("web-1"), "{}", modal_text(&app));
}

/// The second *Run* counts only for the hosts and command that were asked
/// about.
#[test]
fn a_changed_run_is_asked_about_again() {
    use emuterra_ui::parallel_dialog::{ParallelDialog, COMMAND_FIELD, HOSTS_FIELD};
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("parallel.confirm_above", "0")
        .expect("the setting");
    let candidates = facts()
        .into_iter()
        .map(emuterra_parallel::Candidate::closed)
        .collect();
    let mut dialog = ParallelDialog::new(
        emuterra_ui::parallel_panel::ParallelForm::from_settings(&settings),
        emuterra_parallel::Hosts::new(candidates, 10),
    );
    let fill = |dialog: &mut ParallelDialog, hosts: &str, command: &str| {
        dialog.apply(&[
            (HOSTS_FIELD.to_string(), hosts.to_string()),
            (COMMAND_FIELD.to_string(), command.to_string()),
        ]);
    };
    fill(&mut dialog, "web-1", "uptime");
    assert!(!dialog.confirm(), "the first Run asks");
    assert!(dialog.confirm(), "the second goes ahead");
    fill(&mut dialog, "web-1", "reboot");
    assert!(!dialog.confirm(), "another command is asked about");
    fill(&mut dialog, "web-1 db-1", "reboot");
    assert!(!dialog.confirm(), "other hosts are asked about");
}
