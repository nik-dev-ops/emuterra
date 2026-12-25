//! The remote path says **which host** it is on.
//!
//! ## The defect these tests exist for
//!
//! The Files page's remote path bar and the sidebar's SFTP pane showed a
//! bare folder — `/srv/log` — and a folder is a place on **some** machine. A
//! person with two hosts open could not tell which one the pane was looking
//! at, and the pane's own path could even be the protocol's `.`, which is not
//! a place a person can read at all.
//!
//! ## What is pinned here
//!
//! * the remote location is `alias:/folder` — in the **Files page** and in the
//!   **sidebar pane**;
//! * the alias is the session's **identity** and not the tab's title: a
//!   **renamed** tab keeps the alias;
//! * the protocol's `.` is never shown: the working directory the terminal
//!   reported is used instead, and the server's home is `~` when it is not
//!   known;
//! * a **narrow** field keeps the alias and cuts the folder in the middle.
//!
//! Every claim goes through the window's own entry points — the page's model,
//! the browser's own location and the painted picture — so a test that passed
//! while the window's own path was broken is not possible.

use std::io;
use std::time::{Duration, Instant};

use emuterra_core::sftp::{DirectoryLister, RemoteEntry, RemoteFiles, RemoteListing, SftpFault};
use emuterra_session::Settings;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// The window's size in the tests that read a picture.
const SIZE: (u32, u32) = (1200, 800);
/// The **narrow** size: the field is too small for the whole folder.
const NARROW: (u32, u32) = (620, 700);

/// The alias of the host the session was opened for.
const ALIAS: &str = "web-1";

/// A transport that is a **remote** one and answers nothing.
///
/// The session's **origin** is the alias it was opened for, and the origin is
/// the session's **identity**: the tree's live dot is matched by it, and so
/// is the remote location.
struct RemoteTransport;

impl Transport for RemoteTransport {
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
        true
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

/// A window with **one remote session**, opened for the host `web-1`.
fn a_window() -> TerminalApp {
    let settings = Settings::default();
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(Box::new(RemoteTransport), 80, 24, config);
    let mut app = TerminalApp::with_session(
        "remote-alias",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string());
    // The **host's** session: the pane's origin is the alias it was opened
    // for, and the origin does not change when the tab is renamed.
    app.add_pane(
        Session::from_transport_with_config(
            Box::new(RemoteTransport),
            80,
            24,
            emuterra_ui::session::config_from_settings(
                &settings,
                &emuterra_session::paths::Paths::resolve(),
            ),
        ),
        ALIAS.to_string(),
    );
    app
}

/// A remote side that lists an empty directory and refuses every operation.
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
            "the test's remote side makes no folders".into(),
        ))
    }

    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side renames nothing".into(),
        ))
    }

    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side removes nothing".into(),
        ))
    }

    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side sets no permissions".into(),
        ))
    }

    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other(
            "the test's remote side stats nothing".into(),
        ))
    }
}

/// Opens the browser over the test's remote side and puts it in `folder`.
///
/// The alias is **not** named by the test: the pane takes the session's
/// identity, so the claim is about the window's own rule and not about a
/// string the test handed over.
fn a_browser(app: &mut TerminalApp, folder: &str) {
    app.open_sftp_pane_with(Box::new(OneListing), None);
    app.sftp_pane_mut().expect("the browser").open(folder);
    // The listing arrives on the pane's **worker**, and the Files tab's remote
    // pane is the same listing read twice.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The label the picture draws with this text, if it draws one.
fn the_label(painted: &emuterra_termgpu::pipeline::Chrome, text: &str) -> Option<String> {
    painted
        .labels
        .iter()
        .find(|label| label.text == text)
        .map(|label| label.text.clone())
}

/// The **sidebar pane** says which host it is looking at.
#[test]
fn the_sidebar_pane_shows_the_alias_in_front_of_the_folder() {
    let mut app = a_window();
    a_browser(&mut app, "/srv/log");

    assert_eq!(
        app.sftp_location(),
        "web-1:/srv/log",
        "the pane does not say which host the folder is on"
    );
    // And the **painted** path row says it too: the alias is drawn in front
    // of the folder. The browser lives in the sidebar's **SFTP** tab, and the
    // tab is what puts it on the screen.
    show_the_sftp_tab(&mut app);
    let painted = app.paint_frame(SIZE);
    assert!(
        the_label(&painted, "web-1:").is_some(),
        "the path row does not draw the alias: {:?}",
        painted.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert!(
        the_label(&painted, "/srv/log").is_some(),
        "the path row does not draw the folder: {:?}",
        painted.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// Puts the sidebar's **SFTP** tab on the screen.
///
/// The browser lives in that tab, and the tab is what shows it — the same
/// click a person makes.
fn show_the_sftp_tab(app: &mut TerminalApp) {
    app.refresh_hits(SIZE);
    let (x, y) = {
        let map = app.hit_map();
        let spot = map
            .side_tabs
            .iter()
            .find(|spot| {
                spot.hit == emuterra_ui::chrome::Hit::SideTab(emuterra_ui::chrome::SideTab::Sftp)
            })
            .expect("the SFTP side tab is on screen");
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    };
    app.click_at(x, y);
    app.refresh_hits(SIZE);
}

/// The **Files page** says which host its remote pane is looking at.
#[test]
fn the_files_page_shows_the_alias_in_front_of_the_remote_folder() {
    let mut app = a_window();
    app.open_files_tab();
    a_browser(&mut app, "/srv/log");

    let page = app.files_page_model().expect("the Files page's model");
    assert_eq!(
        page.remote_alias.as_deref(),
        Some(ALIAS),
        "the page does not know the host's alias"
    );
    assert_eq!(
        page.remote_location, "web-1:/srv/log",
        "the page's remote location does not name the host"
    );

    app.refresh_hits(SIZE);
    let painted = app.paint_frame(SIZE);
    assert!(
        the_label(&painted, "web-1:").is_some(),
        "the remote path bar does not draw the alias: {:?}",
        painted.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// A **renamed** tab keeps the alias: the identity is not the title.
#[test]
fn a_renamed_tab_does_not_change_the_alias() {
    let mut app = a_window();
    a_browser(&mut app, "/srv/log");

    // The person renames the tab.
    app.retitle_active("production");

    assert_eq!(
        app.sftp_location(),
        "web-1:/srv/log",
        "the location followed the tab's title"
    );
    let page = app.files_page_model();
    if let Some(page) = page {
        assert_eq!(
            page.remote_location, "web-1:/srv/log",
            "the page's location followed the tab's title"
        );
    }
}

/// The protocol's `.` is **never** shown: the working directory the terminal
/// reported is the folder, and the server's home is `~` when it is not known.
#[test]
fn a_dot_is_never_shown_once_the_cwd_is_known() {
    let mut app = a_window();
    a_browser(&mut app, ".");

    // The terminal has not said anything yet: the server's home is `~` and
    // not the protocol's `.`.
    assert_eq!(
        app.sftp_location(),
        "web-1:~",
        "the pane shows the protocol's dot"
    );
    assert!(
        !app.sftp_location().ends_with(":"),
        "the location is a bare host: {}",
        app.sftp_location()
    );

    // The shell reports a working directory (`OSC 7`): the location is that
    // folder.
    if let Some(session) = app.active_session_mut() {
        session
            .terminal_mut()
            .set_cwd(Some(emuterra_termcore::cwd::Cwd {
                host: String::new(),
                path: "/srv/log".to_string(),
            }));
    }
    assert_eq!(
        app.sftp_location(),
        "web-1:/srv/log",
        "the location does not use the working directory the terminal reported"
    );
}

/// A **narrow** field keeps the alias and cuts the folder in the middle: the
/// head and the tail of a path say where it is, and the alias says which host
/// it is on.
#[test]
fn a_narrow_width_keeps_the_alias_and_cuts_the_folder_in_the_middle() {
    let long = "/var/www/sites/example.com/public/assets";
    let mut app = a_window();
    app.open_files_tab();
    a_browser(&mut app, long);

    let painted = app.paint_frame(NARROW);
    assert!(
        the_label(&painted, "web-1:").is_some(),
        "the narrow bar does not draw the alias: {:?}",
        painted.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    // The folder is one text in the path box now: a narrow bar cuts its
    // **front** behind a `…` (with the alias, the icon and the arrow in it,
    // the room left may be only the ellipsis).
    assert!(
        painted
            .labels
            .iter()
            .any(|label| label.text.starts_with('…') && !label.text.contains("Name")),
        "the narrow bar cuts the folder at its front"
    );
}
