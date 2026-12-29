//! The **Diagnostics page** — the findings, and the two answers.
//!
//! ## What is under test
//!
//! The **model**, and the four rules the page cannot break:
//!
//! * every kind of diagnostic the parser has is a **row** of the page —
//!   nine kinds, planted in fixture configs (never in a real `~/.ssh/config`);
//! * the page's rows are the **findings model's** rows — the same
//!   `Finding`s, the same path, the same *Open* and *Copy location* answers —
//!   and the page holds **no second copy**;
//! * the page is a **page** and not a panel: the terminal behind it is not
//!   covered by a floating sheet and the session behind keeps running;
//! * and the page's **own keys** are the page's: every other key reaches the
//!   shell behind it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use emuterra_session::config_report::{self, Finding};
use emuterra_ui::app::{Action, Bindings, Focus, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{ClipError, Clipboard};
use emuterra_ui::diagnostics_page::{self, DiagnosticsOutcome, DiagnosticsPage};
use emuterra_ui::urls::FileOpener;

/// The nine kinds of diagnostic the parser has.
///
/// The list is written out here **on purpose**: the page has to have a row for
/// every kind the parser can produce, and a test that read the kinds out of
/// the parser's own enum would pass when a new kind was added — which is
/// exactly the day the page would be missing a row.
const NINE_KINDS: [&str; 9] = [
    "unterminated-quote",
    "unknown-directive",
    "bad-value",
    "missing-include",
    "include-cycle",
    "include-depth",
    "unsupported-match",
    "unreadable-file",
    "empty-pattern",
];

/// An opener that **records** what it was asked to open and opens nothing.
///
/// A test that launched an editor would open a window on somebody's screen.
#[derive(Default)]
struct RecordingOpener {
    opened: Mutex<Vec<PathBuf>>,
}

impl FileOpener for RecordingOpener {
    fn open_file(&self, path: &Path) -> Result<(), String> {
        self.opened.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

/// A clipboard that keeps what it was given.
#[derive(Default)]
struct RecordingClipboard {
    text: Mutex<Option<String>>,
}

impl Clipboard for RecordingClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        *self.text.lock().unwrap() = Some(text.to_string());
        Ok(())
    }

    fn get_text(&self) -> Result<String, ClipError> {
        self.text.lock().unwrap().clone().ok_or(ClipError::Empty)
    }

    fn has_text(&self) -> bool {
        self.text.lock().unwrap().is_some()
    }

    fn is_available(&self) -> bool {
        true
    }
}

/// Writes a file under `dir` and returns its path.
fn write(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, body).unwrap();
    path
}

/// The findings of one config file.
fn findings_of(path: &Path) -> Vec<Finding> {
    config_report::collect(path).findings
}

/// Every kind of diagnostic, planted in fixture configs.
///
/// **Five** configs, because some of the faults cannot live in the same file:
/// a cycle and a missing include are both about `Include`, and a config that
/// has both is not a config anybody writes.
fn planted() -> Vec<Finding> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut all = Vec::new();

    // --- the faults of one file ------------------------------------------------
    let a = root.join("a");
    std::fs::create_dir_all(&a).unwrap();
    let main = write(
        &a,
        "config",
        "Host web-1\n\
         HostName 192.0.2.10\n\
         \n\
         Host\n\
         \n\
         Host db-1\n\
         Port not-a-number\n\
         \n\
         Host app-2\n\
         HostName \"192.0.2.11\n\
         \n\
         Match exec \"true\"\n\
         \n\
         Host stage-1\n\
         StrictHostKeyChecking maybe\n\
         Frobnicate yes\n",
    );
    all.extend(findings_of(&main));

    // --- a missing include, **in an included file** ----------------------------
    //
    // The include is in the *included* file on purpose: the risk is
    // "drop the included files' diagnostics from the shared function", and a
    // fault in the main file would not catch it.
    let b = root.join("b");
    std::fs::create_dir_all(&b).unwrap();
    let inc = write(&b, "extra.conf", "Include no-such-file.conf\n");
    let main_b = write(&b, "config", "Include extra.conf\nHost web-1\n");
    assert!(
        findings_of(&main_b)
            .iter()
            .any(|f| f.kind == "missing-include"),
        "the missing include of an included file is a finding"
    );
    let _ = inc;
    all.extend(findings_of(&main_b));

    // --- a cycle ---------------------------------------------------------------
    //
    // `a.conf` includes `b.conf` and `b.conf` includes `a.conf` again: the
    // second time round, the file is already in the set of the files that were
    // read, and that is the cycle.
    let c = root.join("c");
    std::fs::create_dir_all(&c).unwrap();
    write(&c, "b.conf", "Include a.conf\n");
    let main_c = write(&c, "a.conf", "Include b.conf\n");
    all.extend(findings_of(&main_c));

    // --- a nesting deeper than the limit ---------------------------------------
    let d = root.join("d");
    std::fs::create_dir_all(&d).unwrap();
    for i in 0..8 {
        write(
            &d,
            &format!("f{i}.conf"),
            &format!("Include f{}.conf\n", i + 1),
        );
    }
    write(&d, "f8.conf", "Host web-1\n");
    let main_d = write(&d, "config", "Include f0.conf\n");
    all.extend(findings_of(&main_d));

    // --- an unreadable file ----------------------------------------------------
    let e = root.join("e");
    std::fs::create_dir_all(&e).unwrap();
    // A directory is never read as a config; a file over the 1 MiB bound is
    // the unreadable one.
    std::fs::write(e.join("huge.conf"), vec![b'#'; 1024 * 1024 + 1]).unwrap();
    let main_e = write(&e, "config", "Include huge.conf\n");
    all.extend(findings_of(&main_e));

    all
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// A window with **one live session**, and a config that has **one** fault.
///
/// The same shape `tests/help_page.rs` uses: a window whose copy has no
/// session is a different window, and a claim about the *window* would then
/// be measuring a refusal instead of the rule.
fn an_app(config: &Path) -> TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "diagnostics",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config.to_path_buf(),
        bookmarks: config.with_file_name("bookmarks.toml"),
        settings_path: None,
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 5,
        clipboard_clear_s: 5,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    })
}

/// A window whose config has **one** fault, and the config's path.
fn an_app_with_one_fault() -> (TerminalApp, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let config = write(
        dir.path(),
        "config",
        "Host web-1\n  HostName 192.0.2.10\n  Frobnicate yes\n",
    );
    (an_app(&config), config)
}

/// A named key, as the window's own key table says it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// The claims
// ---------------------------------------------------------------------------

/// Every kind of diagnostic has a row of the page.
#[test]
fn every_diagnostic_kind_has_a_row() {
    let all = planted();
    let kinds: BTreeSet<&str> = all.iter().map(|f| f.kind).collect();
    for kind in NINE_KINDS {
        assert!(
            kinds.contains(kind),
            "the kind `{kind}` was not planted; the kinds that were: {kinds:?}"
        );
    }

    // And every finding is a **row**: the page's rows hold one item per
    // finding, and the page is built from the same collection.
    let page = DiagnosticsPage::new(all.clone());
    let rows = page.rows();
    assert_eq!(rows.len(), all.len(), "one row per finding");
    for (row, finding) in rows.iter().zip(all.iter()) {
        assert_eq!(row.location, finding.location());
        assert_eq!(row.message, finding.message);
    }
}

/// The page's rows are the **findings model's** rows — the page holds no
/// second copy of a finding.
///
/// The claim is about the **shape**: a page that kept its own copy of the
/// findings would drift from the collection the moment a diagnostic grew a
/// field, and the window and `emt validate` would answer two different
/// questions.
#[test]
fn the_pages_rows_are_the_findings_and_not_a_copy() {
    let all = planted();
    let page = DiagnosticsPage::new(all.clone());
    // The **rows** are a projection: the same locations, in the same order.
    let locations: Vec<String> = all.iter().map(|f| f.location()).collect();
    let rows: Vec<String> = page.rows().into_iter().map(|r| r.location).collect();
    assert_eq!(
        rows, locations,
        "the page's rows are the findings' own locations, in their own order"
    );
    // And the **answers** are the findings' answers: an activation of a row
    // opens **that** row's file.
    for index in 0..all.len() {
        assert_eq!(
            page.activation(index),
            Some(DiagnosticsOutcome::Open(index)),
            "the row that was activated is the row that opens"
        );
    }
    assert_eq!(
        page.activation(all.len()),
        None,
        "and a row that is not there opens nothing"
    );
}

/// The findings of an **included** file are in the page.
///
/// The claim: the collection holds the included
/// files' diagnostics too. A collector that read only the main file would
/// report a config with a missing include as clean.
#[test]
fn the_findings_of_an_included_file_are_in_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let inc = write(dir.path(), "extra.conf", "Include no-such-file.conf\n");
    let main = write(dir.path(), "config", "Include extra.conf\nHost web-1\n");
    let all = findings_of(&main);
    assert!(
        all.iter()
            .any(|f| f.kind == "missing-include" && f.file == inc),
        "the included file's own fault is a finding: {all:?}"
    );
}

/// **Enter opens the file** through the opener — and the **file**, and not the
/// line.
#[test]
fn enter_opens_the_file_through_the_opener() {
    let dir = tempfile::tempdir().unwrap();
    let config = write(
        dir.path(),
        "config",
        "Host web-1\n  Frobnicate yes\n\nHost db-1\n  Blah blah\n",
    );
    let page = DiagnosticsPage::from_path(&config);
    assert_eq!(page.findings().len(), 2);

    // The **activation** of the first row is the first row's file.
    assert_eq!(page.activation(0), Some(DiagnosticsOutcome::Open(0)));

    let opener = RecordingOpener::default();
    page.open_at(0, &opener).expect("the file was opened");
    let opened = opener.opened.lock().unwrap().clone();
    assert_eq!(opened, vec![config.clone()], "the config file, and no line");
}

/// ***Copy location* copies `file:line`**.
#[test]
fn copy_location_copies_file_colon_line() {
    let dir = tempfile::tempdir().unwrap();
    let config = write(dir.path(), "config", "Host web-1\n  Frobnicate yes\n");
    let mut page = DiagnosticsPage::from_path(&config);
    page.select(0);
    let mut clipboard = RecordingClipboard::default();
    let copied = page.copy_location(&mut clipboard).expect("it was copied");
    assert_eq!(copied, format!("{}:2", config.display()));
    assert_eq!(
        clipboard.get_text().unwrap(),
        format!("{}:2", config.display()),
        "the clipboard holds the location"
    );
}

/// The start-up note counts the problems.
#[test]
fn the_start_up_note_counts_the_problems() {
    let note = diagnostics_page::start_up_note(3).expect("a note");
    assert!(note.contains('3'), "{note}");
    assert!(note.contains("SSH config diagnostics"), "{note}");
    assert!(
        diagnostics_page::start_up_note(0).is_none(),
        "a clean config is not news"
    );
}

/// A clean config says so.
#[test]
fn a_clean_config_shows_the_empty_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let config = write(dir.path(), "config", "Host web-1\n  HostName 192.0.2.10\n");
    let page = DiagnosticsPage::from_path(&config);
    assert!(page.findings().is_empty());
    assert_eq!(
        page.summary(),
        emuterra_session::tr!("diagnostics-page.summary-empty"),
        "a clean summary uses the dedicated sentence without a file separator"
    );
    let empty =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::Diagnostics);
    assert_eq!(
        empty.sentence,
        emuterra_session::tr!(diagnostics_page::CLEAN_SENTENCE),
        "the page says so"
    );
}

/// The page is a **page** and not a panel: the terminal behind it is not
/// covered by a floating sheet, and the session behind keeps running.
///
/// The **panel** was a floating sheet: it took the keyboard, the terminal
/// behind it stopped, and it was thrown away when it closed. The page is a
/// **tab** in the strip, the terminal behind it keeps running, and every key
/// the page does not want reaches it.
#[test]
fn the_diagnostics_page_is_a_page_and_not_a_panel() {
    let (mut app, _config) = an_app_with_one_fault();
    assert!(
        app.open_diagnostics_page(),
        "the page opened: the note is `{}`",
        app.note()
    );
    assert!(app.diagnostics_page_is_shown(), "the page is showing");
    assert!(
        !app.modal_is_open(),
        "and it is not a panel over the terminal: a page is a tab"
    );

    // The **session behind keeps running**: a letter reaches the shell.
    assert!(
        matches!(app.press(typed('l')), Some(Action::Write(_))),
        "the letter reached the shell behind the page"
    );
}

/// The page's **own keys** are the page's, and every other key reaches the
/// shell.
///
/// A page is not a keyboard trap: a person reading the findings can type a
/// command into the terminal behind the page.
#[test]
fn the_pages_own_keys_are_the_pages_and_not_the_shells() {
    let (mut app, _config) = an_app_with_one_fault();
    app.open_diagnostics_page();
    assert_eq!(app.focus(), Focus::Diagnostics, "the page has the keyboard");

    // `Down` is the page's: it moves the choice.
    assert!(app
        .press(named(winit::keyboard::NamedKey::ArrowDown))
        .is_none());
    let page = app.diagnostics_page_model().expect("the page");
    assert_eq!(
        page.selected,
        Some(0),
        "the first finding is the chosen one"
    );

    // `Tab` walks the page's places — the rows and the foot's two answers.
    assert!(app.press(named(winit::keyboard::NamedKey::Tab)).is_none());
    assert_eq!(
        app.diagnostics_page_model().expect("the page").region,
        emuterra_ui::diagnostics_page::DiagnosticsRegion::Open,
        "the foot's *Open* button has the keyboard"
    );

    // `Esc` gives the keyboard back to the shell, and the page **stays**: a
    // page is a tab, and the tab behind it is still running.
    assert!(app
        .press(named(winit::keyboard::NamedKey::Escape))
        .is_none());
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the shell has the keyboard back"
    );
    assert!(
        app.diagnostics_page_is_shown(),
        "and the page is still showing: a page is a tab"
    );
}

/// The foot's two answers are **targets of their own**, and the rows are too.
///
/// A button drawn at one place and clicked at another is a button that does
/// nothing, and no screenshot shows it — so the targets are built from the
/// **same** layout the painter draws.
#[test]
fn the_pages_rows_and_buttons_are_targets() {
    let (mut app, _config) = an_app_with_one_fault();
    app.open_diagnostics_page();
    // The frame's own hit map, through the window's **own** entry point: a
    // test that pokes at internals passes while the window's path is broken.
    app.refresh_hits((1200, 800));
    let map = app.hit_map();
    assert!(
        map.diagnostics_hits
            .iter()
            .any(|s| matches!(s.hit, emuterra_ui::chrome::Hit::DiagnosticsRow(0))),
        "the first finding is a target"
    );
    assert!(
        map.diagnostics_hits
            .iter()
            .any(|s| s.hit == emuterra_ui::chrome::Hit::DiagnosticsOpen),
        "*Open* is a target"
    );
    assert!(
        map.diagnostics_hits
            .iter()
            .any(|s| s.hit == emuterra_ui::chrome::Hit::DiagnosticsCopy),
        "*Copy location* is a target"
    );
}

/// A problem inside a `Host` block names the host in its row.
#[test]
fn a_row_names_the_host_its_problem_belongs_to() {
    let dir = tempfile::tempdir().unwrap();
    let config = write(
        dir.path(),
        "config",
        "Frobnicate yes\nHost web-1\n  User x\n\nHost db-1\n  Blah blah\n",
    );
    let page = DiagnosticsPage::from_path(&config);
    let rows = page.rows();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        !rows[0].message.contains("host:"),
        "a header problem belongs to no host: {rows:?}"
    );
    assert!(
        rows[1].message.contains("db-1"),
        "the block's host is named: {rows:?}"
    );
}

/// More findings than the page holds: walking to the last one draws it, and a
/// click answers for the row that is drawn under it.
#[test]
fn a_long_list_of_findings_scrolls_to_the_chosen_one() {
    const WINDOW: (u32, u32) = (900, 600);
    let dir = tempfile::tempdir().unwrap();
    // Each finding names its own directive, early enough not to be cut.
    let lines: String = (0..100).map(|i| format!("  Z{i:03} yes\n")).collect();
    let body = format!("Host web-1\n{lines}");
    let mut app = an_app(&write(dir.path(), "config", &body));
    app.set_window_size(WINDOW);
    assert!(app.open_diagnostics_page());
    for _ in 0..100 {
        app.diagnostics_page_press(named(winit::keyboard::NamedKey::ArrowDown));
    }
    let model = app.diagnostics_page_model().expect("the page");
    let chosen = model.selected.expect("a chosen finding");
    assert!(chosen >= 99, "{chosen}");
    let drawn_at = |app: &mut TerminalApp, finding: usize| {
        let start = format!("unknown directive `Z{finding:03}`");
        app.paint_frame(WINDOW)
            .labels
            .iter()
            .find(|label| label.text.starts_with(&start))
            .map(|label| (label.x + 1.0, label.y + 1.0))
    };
    assert!(drawn_at(&mut app, 99).is_some(), "not drawn");
    let above = drawn_at(&mut app, 98).expect("the one before it is drawn");
    app.click_at(above.0, above.1);
    assert_eq!(app.diagnostics_page_model().unwrap().selected, Some(98));
}
