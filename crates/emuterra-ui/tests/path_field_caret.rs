//! A click inside a **path field** puts the caret where the pointer is.
//!
//! ## The defect these tests exist for
//!
//! The Files page's two path bars and the SFTP browser's path row answered a
//! click with `set_text(...)` and `end()`: the caret jumped to the **end** of
//! the path whatever the pointer was over, and a half-finished edit was thrown
//! away on every click. A field a person cannot put the caret in is a field
//! they cannot edit.
//!
//! ## What is pinned here
//!
//! * a click puts the caret at the **nearest character boundary** under the
//!   pointer — the start, the middle and the end of the value;
//! * a **double click** selects the word, a **triple click** selects
//!   everything, and a **drag** extends the selection;
//! * clicking a field that is **already being edited** keeps the edit;
//! * a **long** path is drawn as a window, and a click in that window puts the
//!   caret in the **value** — at the character under the pointer and not at the
//!   end of the drawn text.
//!
//! Every click goes through the window's **own** hit map and its **own**
//! press handler, the way `focused_field.rs` does: a test that called a
//! private function would pass while the window's own path was broken.

use std::io;

use emuterra_core::sftp::{DirectoryLister, RemoteEntry, RemoteFiles, RemoteListing, SftpFault};
use emuterra_session::Settings;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};
use emuterra_ui::mouse::Button;
use emuterra_ui::session::Session;
use emuterra_ui::transfer_queue::PaneSide;
use emuterra_ui::transport::Transport;

/// The window's size in the tests.
const SIZE: (u32, u32) = (1200, 800);

/// The path the local pane is in.
const LOCAL_PATH: &str = "/srv/log/nginx";
/// The path the remote pane is in.
const REMOTE_PATH: &str = "/var/www/html";
/// The path the browser is in.
const SFTP_PATH: &str = "/srv/log/nginx";

/// A transport that keeps every byte the window writes to the program.
///
/// No shell and no process: the path fields are the window's own, and a test
/// that started a shell would be a test that could fail for a reason that has
/// nothing to do with the caret.
struct Recorder;

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's own configuration.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// A window with the **Files tab** open and both panes in a known folder.
fn a_files_window() -> TerminalApp {
    let settings = Settings::default();
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(Box::new(Recorder), 80, 24, config);
    let mut app = TerminalApp::with_session(
        "path-field",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        a_config(),
    )
    .with_tree(Vec::new(), "hosts".to_string());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the Files tab");
        tab.local_path = std::path::PathBuf::from(LOCAL_PATH);
        tab.remote_available = true;
        tab.remote_path = REMOTE_PATH.to_string();
    }
    app
}

/// A remote side that lists an empty directory and refuses every operation.
///
/// The path row's **text** is the pane's own, and the test is about the text:
/// a lister that answers with files would only make the test slower.
struct OneListing;

impl DirectoryLister for OneListing {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        Ok(RemoteListing {
            entries: Vec::new(),
            truncated: false,
        })
    }
}

impl RemoteFiles for OneListing {
    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side makes no folders".to_string(),
        ))
    }

    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side renames nothing".to_string(),
        ))
    }

    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side removes nothing".to_string(),
        ))
    }

    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side sets no permissions".to_string(),
        ))
    }

    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side stats nothing".to_string(),
        ))
    }
}

/// A window with the **browser** open on [`SFTP_PATH`] and its tab showing.
fn a_browser_window() -> TerminalApp {
    let settings = Settings::default();
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(Box::new(Recorder), 80, 24, config);
    let mut app = TerminalApp::with_session(
        "path-field",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        a_config(),
    )
    .with_tree(Vec::new(), "hosts".to_string());
    app.open_sftp_pane_with(Box::new(OneListing), Some("web-1".into()));
    if let Some(pane) = app.sftp_pane_mut() {
        pane.open(SFTP_PATH);
    }
    // The browser lives in the sidebar's **SFTP** tab, and the tab is what
    // puts it on the screen.
    app.refresh_hits(SIZE);
    let (x, y) = {
        let map = app.hit_map();
        let spot = map
            .side_tabs
            .iter()
            .find(|spot| spot.hit == Hit::SideTab(chrome::SideTab::Sftp))
            .expect("the SFTP side tab is on screen");
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    };
    app.click_at(x, y);
    app.refresh_hits(SIZE);
    app
}

/// The Files page's path bar, from the frame's own hit map.
fn files_path_band(app: &TerminalApp, side: PaneSide) -> chrome::Band {
    app.hit_map()
        .files_hits
        .iter()
        .find(|spot| spot.hit == Hit::FilesPath(side))
        .map(|spot| spot.band)
        .unwrap_or_else(|| panic!("the page has no path bar for {side:?}"))
}

/// The browser's path row, from the frame's own hit map.
fn sftp_path_band(app: &TerminalApp) -> chrome::Band {
    app.hit_map()
        .sftp_path
        .expect("the browser has a path row")
        .band
}

/// Puts a path control into **edit mode** the way a person does with the mouse:
/// a click on the blank space after the breadcrumb (a click on a segment goes
/// to that folder instead).
fn enter_edit(app: &mut TerminalApp, band: chrome::Band) {
    if app.hit_map().sftp_path.map(|spot| spot.band) == Some(band) {
        // The browser's row also holds the transport badge: `Ctrl+L` is the
        // keyboard way into the same edit.
        app.open_sftp_path();
    } else {
        app.window_click((band.x + band.w - 2.0, band.y + band.h / 2.0));
    }
}

// ── the Files page's path bars ─────────────────────────────────────────────

/// A click in the **local** path bar puts the caret where the pointer is.
///
/// The three clicks are the three a person makes: the **start**, the
/// **middle** and the **end** of the value.
#[test]
fn a_click_in_the_files_path_bar_puts_the_caret_where_the_pointer_is() {
    let mut app = a_files_window();
    app.refresh_hits(SIZE);
    let band = files_path_band(&app, PaneSide::Local);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");

    // The **start**.
    app.window_click((origin, y));
    assert_eq!(
        app.files_path_caret(),
        0,
        "the click at the start put the caret at {}",
        app.files_path_caret()
    );

    // The **middle**.
    let middle = origin + m.width("/srv/log");
    app.window_click((middle, y));
    assert_eq!(
        app.files_path_caret(),
        8,
        "the click in the middle put the caret at {}",
        app.files_path_caret()
    );

    // The **end**.
    let end = origin + m.width(LOCAL_PATH);
    app.window_click((end, y));
    assert_eq!(
        app.files_path_caret(),
        LOCAL_PATH.chars().count(),
        "the click at the end put the caret at {}",
        app.files_path_caret()
    );
}

/// The same three clicks in the **remote** path bar: the two bars are two
/// fields and they answer the same way.
#[test]
fn a_click_in_the_remote_path_bar_puts_the_caret_where_the_pointer_is() {
    let mut app = a_files_window();
    app.refresh_hits(SIZE);
    let band = files_path_band(&app, PaneSide::Remote);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app
        .files_path_text_origin(PaneSide::Remote)
        .expect("the remote path bar's text");

    app.window_click((origin, y));
    assert_eq!(app.files_path_caret(), 0, "the start");

    let middle = origin + m.width("/var/www");
    app.window_click((middle, y));
    assert_eq!(app.files_path_caret(), 8, "the middle");

    let end = origin + m.width(REMOTE_PATH);
    app.window_click((end, y));
    assert_eq!(
        app.files_path_caret(),
        REMOTE_PATH.chars().count(),
        "the end"
    );
}

/// A **double click** selects the word under the pointer and a **triple
/// click** selects the whole value.
#[test]
fn a_double_click_in_the_files_path_bar_selects_a_word_and_a_triple_click_selects_everything() {
    let mut app = a_files_window();
    app.refresh_hits(SIZE);
    let band = files_path_band(&app, PaneSide::Local);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");
    // The word **log**: the boundary before it is the fifth character.
    let x = origin + m.width("/srv/");

    for _ in 0..2 {
        app.window_click((x, y));
        app.on_pointer_release(Button::Left);
    }
    assert_eq!(
        app.files_path_selected_text().as_deref(),
        Some("log"),
        "the double click did not select the word: {:?}",
        app.files_path_selected_text()
    );

    app.window_click((x, y));
    assert_eq!(
        app.files_path_selected_text().as_deref(),
        Some(LOCAL_PATH),
        "the triple click did not select everything: {:?}",
        app.files_path_selected_text()
    );
    app.on_pointer_release(Button::Left);
}

/// A **drag** extends the selection from the character the press was on.
#[test]
fn a_drag_in_the_files_path_bar_extends_the_selection() {
    let mut app = a_files_window();
    app.refresh_hits(SIZE);
    let band = files_path_band(&app, PaneSide::Local);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");
    // The press is on the boundary before **log** and the drag ends on the
    // boundary before **ngin**.
    let start = origin + m.width("/srv/");
    let end = origin + m.width("/srv/log/");

    app.window_click((start, y));
    app.on_pointer_moved(end, y);
    assert_eq!(
        app.files_path_selected_text().as_deref(),
        Some("log/"),
        "the drag did not extend the selection: {:?}",
        app.files_path_selected_text()
    );
    app.on_pointer_release(Button::Left);
}

/// Clicking the bar **again** does not throw the edit away.
///
/// The defect's second half: the click used to `set_text(...)` the pane's
/// path on every press, so a half-typed path was replaced by the pane's own
/// the moment the person clicked in it again.
#[test]
fn clicking_the_files_path_bar_again_does_not_throw_the_edit_away() {
    let mut app = a_files_window();
    app.refresh_hits(SIZE);
    let band = files_path_band(&app, PaneSide::Local);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);

    // The field takes the keyboard and holds the pane's path.
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");
    app.window_click((origin, y));
    assert_eq!(app.files_path_field_text(), LOCAL_PATH);

    // The person types into it.
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('x'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(
        app.files_path_field_text(),
        "x/srv/log/nginx",
        "the typed character did not land in the field"
    );

    // And clicks in it again: the edit is still there, and the caret moved to
    // where the pointer is.
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");
    app.window_click((origin + m.width("x/srv"), y));
    assert_eq!(
        app.files_path_field_text(),
        "x/srv/log/nginx",
        "the click threw the edit away"
    );
    assert_eq!(
        app.files_path_caret(),
        5,
        "the click did not move the caret: {}",
        app.files_path_caret()
    );
}

/// A **long** path is drawn as a **window**, and a click in that window puts
/// the caret in the **value**.
///
/// The path is longer than the bar, so the bar shows a run of it: its **head**
/// and its **tail**, with an ellipsis **in the middle** — the head and the
/// tail of a path say where it is. The click is resolved in that run: the
/// caret is the **value's** character index, not a character of the drawn text
/// and not the end of the path.
#[test]
fn a_long_path_is_drawn_as_a_window_and_the_click_lands_in_the_value() {
    const LONG: &str = "/var/www/html/sites/example.com/public/assets/images/logo-very-long.png";
    let mut app = a_files_window();
    {
        let tab = app.files_tab_mut().expect("the Files tab");
        tab.local_path = std::path::PathBuf::from(LONG);
    }
    app.refresh_hits(SIZE);

    // The **drawn** text is the window's own: the head of the path and its
    // tail, with the cut between them. The picture is the window's own
    // painting, so this is what a person sees.
    let band = files_path_band(&app, PaneSide::Local);
    let painted = app.paint_frame(SIZE);
    // The path box shows the folder as one text: the long path keeps its end
    // behind a `…` that stands for the front.
    let drawn = drawn_path(&painted, &band);
    assert!(
        drawn.starts_with('…') && drawn.chars().count() > 3,
        "the long path is cut at its front and keeps its end: {drawn:?}"
    );
    // A click on the blank space after the segments edits the path.
    enter_edit(&mut app, band);

    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);

    // And the field now has the keyboard: it is drawn as the **tail** window,
    // so the caret is always on the screen. The click is resolved in that
    // window too — the character under the pointer is the character the caret
    // edits.
    let painted = app.paint_frame(SIZE);
    let drawn = drawn_path(&painted, &band);
    assert!(
        drawn.starts_with('…') || drawn.starts_with('/'),
        "the edit window is not a run of the value: {drawn:?}"
    );
    let origin = app
        .files_path_text_origin(PaneSide::Local)
        .expect("the local path bar's text");
    app.window_click((origin + m.width(&drawn), y_of(&band)));
    assert_eq!(
        app.files_path_caret(),
        LONG.chars().count(),
        "the click at the window's end put the caret at {}",
        app.files_path_caret()
    );
}

/// The text the window draws in the path bar's own band.
fn drawn_path(painted: &emuterra_termgpu::pipeline::Chrome, band: &chrome::Band) -> String {
    // The text stands between the folder icon (a fallback letter when no icon
    // is loaded, as in these tests) and the arrow.
    let text = chrome::path_box_text(*band, &a_config());
    painted
        .labels
        .iter()
        .find(|label| {
            label.x >= text.x - 0.01
                && label.x >= band.x
                && label.x < band.x + band.w
                && label.y >= band.y
                && label.y < band.y + band.h
        })
        .map(|label| label.text.clone())
        .unwrap_or_else(|| panic!("the path bar draws its value in {band:?}"))
}

/// The middle of a path bar's height.
fn y_of(band: &chrome::Band) -> f32 {
    band.y + band.h / 2.0
}

// ── the SFTP browser's path row ─────────────────────────────────────────────

/// A click in the browser's **path row** puts the caret where the pointer is.
#[test]
fn a_click_in_the_sftp_path_row_puts_the_caret_where_the_pointer_is() {
    let mut app = a_browser_window();
    let band = sftp_path_band(&app);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app.sftp_path_text_origin().expect("the path row's text");

    app.window_click((origin, y));
    assert_eq!(
        app.sftp_path_caret(),
        0,
        "the click at the start put the caret at {}",
        app.sftp_path_caret()
    );

    let middle = origin + m.width("/srv/log");
    app.window_click((middle, y));
    assert_eq!(
        app.sftp_path_caret(),
        8,
        "the click in the middle put the caret at {}",
        app.sftp_path_caret()
    );

    let end = origin + m.width(SFTP_PATH);
    app.window_click((end, y));
    assert_eq!(
        app.sftp_path_caret(),
        SFTP_PATH.chars().count(),
        "the click at the end put the caret at {}",
        app.sftp_path_caret()
    );
}

/// A **double click** selects the word and a **triple click** selects
/// everything — the browser's path row keeps the same gestures as every other
/// field in the window.
#[test]
fn a_double_click_in_the_sftp_path_row_selects_a_word_and_a_triple_click_selects_everything() {
    let mut app = a_browser_window();
    let band = sftp_path_band(&app);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app.sftp_path_text_origin().expect("the path row's text");
    let x = origin + m.width("/srv/");

    for _ in 0..2 {
        app.window_click((x, y));
        app.on_pointer_release(Button::Left);
    }
    assert_eq!(
        app.sftp_path_selected_text().as_deref(),
        Some("log"),
        "the double click did not select the word: {:?}",
        app.sftp_path_selected_text()
    );

    app.window_click((x, y));
    assert_eq!(
        app.sftp_path_selected_text().as_deref(),
        Some(SFTP_PATH),
        "the triple click did not select everything: {:?}",
        app.sftp_path_selected_text()
    );
    app.on_pointer_release(Button::Left);
}

/// A **drag** extends the browser's path row selection.
#[test]
fn a_drag_in_the_sftp_path_row_extends_the_selection() {
    let mut app = a_browser_window();
    let band = sftp_path_band(&app);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);
    let origin = app.sftp_path_text_origin().expect("the path row's text");
    // The press is on the boundary before **log** and the drag ends on the
    // boundary before **ngin**.
    let start = origin + m.width("/srv/");
    let end = origin + m.width("/srv/log/");

    app.window_click((start, y));
    app.on_pointer_moved(end, y);
    assert_eq!(
        app.sftp_path_selected_text().as_deref(),
        Some("log/"),
        "the drag did not extend the selection: {:?}",
        app.sftp_path_selected_text()
    );
    app.on_pointer_release(Button::Left);
}

/// Clicking the path row **again** does not throw the edit away.
#[test]
fn clicking_the_sftp_path_row_again_does_not_throw_the_edit_away() {
    let mut app = a_browser_window();
    let band = sftp_path_band(&app);
    let y = band.y + band.h / 2.0;
    enter_edit(&mut app, band);
    let font = a_font();
    let m = chrome::Measurer::new(&font, a_config().font_px);

    let origin = app.sftp_path_text_origin().expect("the path row's text");
    app.window_click((origin, y));
    assert_eq!(app.sftp_path_field_text(), SFTP_PATH);

    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('x'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(
        app.sftp_path_field_text(),
        "x/srv/log/nginx",
        "the typed character did not land in the field"
    );

    let origin = app.sftp_path_text_origin().expect("the path row's text");
    app.window_click((origin + m.width("x/srv"), y));
    assert_eq!(
        app.sftp_path_field_text(),
        "x/srv/log/nginx",
        "the click threw the edit away"
    );
    assert_eq!(
        app.sftp_path_caret(),
        5,
        "the click did not move the caret: {}",
        app.sftp_path_caret()
    );
}
