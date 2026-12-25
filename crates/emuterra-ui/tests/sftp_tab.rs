//! The **SFTP side tab**.
//!
//! ## What this file is for
//!
//! The browser's claims, one test each — and three of them are the sentences
//! the pane owes the person:
//!
//! 1. a listing that was **cut** at `transfer.file_list_limit` says it was
//!    cut;
//! 2. a server that **stopped answering** says *"the server stopped
//!    answering"* and not *"listing…"* for ever;
//! 3. a **symbolic link** is drawn as `->` with its target.
//!
//! ## Why there is no server in this file
//!
//! Because the three sentences above are facts about a **lister**, and a
//! lister is a trait: a scripted one produces a slow server, a server that
//! stops answering and a listing that was cut — deterministically, in a test
//! that does not need a host, a password or a network. The SFTP client over
//! the terminal's own connection is the product's implementation of it, and it
//! is proved by `crates/emuterra-sshfs/tests/client.rs`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use emuterra_core::sftp::{
    DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, RemoteListing, SftpFault,
};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, TreeRow};
use emuterra_ui::sftp_pane::SftpSettings;
use emuterra_ui::sftp_worker::SftpEvent;

// ── the scripted lister ─────────────────────────────────────────────────────

/// A lister that answers from a **script**.
struct Scripted {
    /// What each path answers.
    answers: Mutex<Vec<(String, Result<RemoteListing, SftpFault>)>>,
    /// How long the answer takes.
    delay: Duration,
    /// The paths that were asked for.
    asked: std::sync::Arc<Mutex<Vec<String>>>,
    cancelled: std::sync::Arc<AtomicBool>,
}

impl Scripted {
    fn new(delay: Duration) -> Scripted {
        Scripted {
            answers: Mutex::new(Vec::new()),
            delay,
            asked: std::sync::Arc::new(Mutex::new(Vec::new())),
            cancelled: std::sync::Arc::new(AtomicBool::new(false)),
        }
    }

    fn with(self, path: &str, answer: Result<RemoteListing, SftpFault>) -> Scripted {
        self.answers
            .lock()
            .expect("the script")
            .push((path.to_string(), answer));
        self
    }
}

impl DirectoryLister for Scripted {
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
        self.asked
            .lock()
            .expect("the asked list")
            .push(path.to_string());
        if !self.delay.is_zero() {
            let deadline = std::time::Instant::now() + self.delay;
            while std::time::Instant::now() < deadline && !self.cancelled.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let answers = self.answers.lock().expect("the script");
        for (scripted, answer) in answers.iter() {
            if scripted == path {
                return answer.clone();
            }
        }
        // The **fallback** is the first scripted answer: the pane starts in a
        // directory the test does not name (the start directory), and the test
        // is about what the pane **says** and not about which directory it
        // asked for.
        match answers.first() {
            Some((_, answer)) => answer.clone(),
            None => Err(SftpFault::Other(format!("no answer for {path}"))),
        }
    }
}

/// The **operations** of the scripted lister.
///
/// The pane of this test only lists, and the operations answer that they are
/// **not** available — the scripted lister is a listing and nothing else.
impl RemoteFiles for Scripted {
    fn cancellation_handle(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let cancelled = std::sync::Arc::clone(&self.cancelled);
        Some(std::sync::Arc::new(move || {
            cancelled.store(true, Ordering::SeqCst);
        }))
    }

    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not make folders".to_string(),
        ))
    }

    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not rename".to_string(),
        ))
    }

    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not remove".to_string(),
        ))
    }

    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not set permissions".to_string(),
        ))
    }

    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not stat".to_string(),
        ))
    }
}

#[test]
fn stopping_the_sftp_worker_cancels_and_does_not_join_a_pending_request() {
    let lister = Scripted::new(Duration::from_millis(350)).with("/", listing(vec![]));
    let cancelled = std::sync::Arc::clone(&lister.cancelled);
    let asked = std::sync::Arc::clone(&lister.asked);
    let mut worker = emuterra_ui::sftp_worker::SftpWorker::start(lister);
    assert!(worker.list("/"));

    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while asked.lock().expect("asked paths").is_empty() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(
        !asked.lock().expect("asked paths").is_empty(),
        "worker started"
    );

    let started = std::time::Instant::now();
    worker.stop();
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "stop is bounded"
    );
    assert!(
        cancelled.load(Ordering::SeqCst),
        "stop signals cancellation"
    );
}

/// A file entry.
fn file(name: &str, size: u64) -> RemoteEntry {
    RemoteEntry {
        name: name.to_string(),
        kind: RemoteEntryKind::File,
        size,
        modified: Some(1_700_000_000),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o100_644),
        target: None,
    }
}

/// A directory entry.
fn dir(name: &str) -> RemoteEntry {
    RemoteEntry {
        kind: RemoteEntryKind::Directory,
        ..file(name, 0)
    }
}

/// A **link**, with its target.
fn link(name: &str, target: &str) -> RemoteEntry {
    RemoteEntry {
        kind: RemoteEntryKind::Symlink,
        target: Some(target.to_string()),
        ..file(name, 0)
    }
}

/// A listing of the given entries.
fn listing(entries: Vec<RemoteEntry>) -> Result<RemoteListing, SftpFault> {
    Ok(RemoteListing {
        entries,
        truncated: false,
    })
}

// ── the window ──────────────────────────────────────────────────────────────

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

/// A window with a local shell and one host row.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(
        vec![TreeRow {
            depth: 0,
            label: "web-1".into(),
            kind: emuterra_ui::chrome::RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }],
        "emuterra",
    )
    .set_sftp_settings(SftpSettings::default())
}

/// The pane's note, once the worker has been given a chance to answer.
fn note_after(app: &mut TerminalApp, waited: Duration) -> String {
    let deadline = Instant::now() + waited;
    loop {
        app.collect_sftp_events();
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    app.sftp_note()
}

/// The pane's failed-listing block as one text: title, reason, remedy and the
/// raw details — what a person can read on the screen once the worker answered.
fn block_after(app: &mut TerminalApp, waited: Duration) -> String {
    note_after(app, waited);
    let block = app
        .sftp_pane_view()
        .and_then(|view| view.state)
        .expect("the listing failed, so the pane shows a state block");
    format!(
        "{}
{}
{}
{}",
        block.title, block.reason, block.remedy, block.details
    )
}

// ── the claims ──────────────────────────────────────────────────────────────

#[test]
fn the_tab_lists_the_active_sessions_directory() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO)
        .with("/srv/log", listing(vec![file("a.log", 12), dir("archive")]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));

    // The pane is listing — the old rows dim and the bar runs, in no words —
    // and it does **not** wait for the answer.
    assert!(app
        .sftp_pane_view()
        .is_some_and(|view| view.load.dims_rows()));
    assert_eq!(
        app.sftp_note(),
        "",
        "a listing in flight says nothing in words"
    );
    let note = note_after(&mut app, Duration::from_secs(2));
    assert_eq!(note, "", "the pane had nothing to say: {note}");

    let rows = app.sftp_rows();
    let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    assert!(
        names.contains(&"a.log".to_string()),
        "the listing is not on the screen: {names:?}"
    );
    assert!(
        names.contains(&"archive".to_string()),
        "the directory is not on the screen: {names:?}"
    );
}

#[test]
fn a_slow_listing_does_not_block_a_frame() {
    // "A slow server does not freeze the window".
    let mut app = an_app();
    let lister =
        Scripted::new(Duration::from_secs(2)).with("/srv/log", listing(vec![file("a.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));

    // The **frame** is not blocked: the drain returns at once, and the pane
    // says it is listing while the server thinks about it.
    let started = Instant::now();
    app.collect_sftp_events();
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(200),
        "the frame waited for the server: {elapsed:?}"
    );
    assert_eq!(
        app.sftp_note(),
        "",
        "a listing in flight says nothing in words"
    );
}

/// **Cancel really drops the late answer** (Files redesign, leftover): a
/// listing the person gave up on must not land on the screen when the server
/// finally answers.
#[test]
fn a_cancelled_listing_drops_the_late_answer() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::from_millis(250))
        .with("/srv/log", listing(vec![file("late.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    app.state_button_action(
        emuterra_ui::file_state::StateSurface::Sidebar,
        emuterra_ui::file_state::StateButton::Cancel,
    );
    note_after(&mut app, Duration::from_millis(700));
    let names: Vec<String> = app.sftp_rows().into_iter().map(|row| row.name).collect();
    assert!(
        names.is_empty(),
        "the answer the person cancelled was applied: {names:?}"
    );
    assert!(
        app.sftp_pane_view().and_then(|view| view.state).is_some(),
        "the cancelled pane keeps its block with Retry"
    );
}

#[test]
fn a_cd_in_the_shell_moves_the_pane() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with("/srv/log", listing(vec![file("a.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    note_after(&mut app, Duration::from_millis(300));

    // The shell reports a working directory (`OSC 7`), and the pane follows it
    // — because `sftp.follow_terminal_cwd` is on by default.
    if let Some(session) = app.active_session_mut() {
        session
            .terminal_mut()
            .set_cwd(Some(emuterra_termcore::cwd::Cwd {
                host: String::new(),
                path: "/srv/log".to_string(),
            }));
    }
    assert!(app.sftp_follow_cwd(), "the pane did not follow the shell");
    assert_eq!(app.sftp_path(), "/srv/log");
}

#[test]
fn the_remembered_folder_is_restored_for_the_alias() {
    let mut state = emuterra_session::sftp_state::SftpState::new();
    state.set_folder("web-1", "/srv/log");
    assert_eq!(state.folder("web-1"), Some("/srv/log"));
    // Another alias has its **own** folder: the alias is the session's
    // identity.
    assert_eq!(state.folder("db-1"), None);

    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with("/srv/log", listing(vec![]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    // The pane starts in the **remembered** folder — the state the app holds
    // is read by the pane's own rule.
    let pane_start = app.sftp_start_path(&state);
    assert_eq!(pane_start, "/srv/log");
}

#[test]
fn column_widths_survive_a_restart() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("sftp_state.toml");

    let mut state = emuterra_session::sftp_state::SftpState::new();
    state
        .pane_mut("remote")
        .widths
        .insert("name".to_string(), 42);
    state
        .pane_mut("remote")
        .widths
        .insert("size".to_string(), 9);
    emuterra_session::sftp_state::save(&path, &state).expect("the state is written");

    // The **restart**: the file is read again by another build.
    let read = emuterra_session::sftp_state::load(&path)
        .expect("the state reads")
        .expect("the state is there");
    let pane = read.pane("remote").expect("the remote pane's arrangement");
    assert_eq!(pane.widths.get("name"), Some(&42));
    assert_eq!(pane.widths.get("size"), Some(&9));
}

#[test]
fn middle_click_copies_the_full_path() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with("/srv/log", listing(vec![file("a.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    // The pane is in the directory the test means.
    if let Some(pane) = app.sftp_pane_mut() {
        pane.open("/srv/log");
    }
    note_after(&mut app, Duration::from_millis(300));

    // The cursor is on the first row — a person clicks a row before copying it.
    if let Some(pane) = app.sftp_pane_mut() {
        pane.model().move_cursor(1);
    }
    // The **full path**, and not the name: a person who copies a file out of
    // the browser wants to paste it into a shell.
    let path = app
        .sftp_cursor_path()
        .expect("the path of the cursor's row");
    assert_eq!(path, "/srv/log/a.log");
}

#[test]
fn the_fourth_button_goes_up() {
    let mut app = an_app();
    let lister =
        Scripted::new(Duration::ZERO).with("/srv/log/inner", listing(vec![file("a.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    // The pane is in a subdirectory of its start directory.
    if let Some(pane) = app.sftp_pane_mut() {
        pane.open("/srv/log/inner");
    }
    note_after(&mut app, Duration::from_millis(300));
    assert_eq!(app.sftp_path(), "/srv/log/inner");

    app.sftp_go_up();
    assert_eq!(app.sftp_path(), "/srv/log");
}

#[test]
fn a_local_session_says_there_is_no_remote_side() {
    let mut app = an_app();
    // The window's own door: the session is **local**, so there is no stream
    // and no worker.
    app.open_sftp_pane();
    let note = app.sftp_note();
    // The sentence is the table's row, not a string here.
    let expected =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::SftpTab).sentence;
    assert!(
        note.contains(&expected),
        "the pane did not say that there is no remote side: {note}"
    );
    // **And it really has none**: a local shell must not start a listing
    // worker, because a worker would be a remote side that does not exist.
    let has_remote = app.sftp_pane_mut().map(|pane| pane.has_remote());
    assert_eq!(
        has_remote,
        Some(false),
        "the local session's pane got a listing worker"
    );
    let stream = app
        .active_session_mut()
        .and_then(|session| session.take_sftp_stream());
    assert!(
        stream.is_none(),
        "the local session reported an SFTP stream: a local pane got a remote side"
    );
}

/// **The pane asks for `.` — the server's home — and never for `~`.**
///
/// SFTP servers do not expand `~`: OpenSSH's `sftp-server` treats it as a
/// relative name, and the `OPENDIR` comes back `STATUS`. `.` is the protocol's
/// own word for the home the session starts in, and OpenSSH's own `sftp` asks
/// for it first. A shell that reported its directory (`OSC 7`) still wins,
/// because that is where the person is.
#[test]
fn the_initial_path_is_the_servers_home_and_not_a_tilde() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(".", listing(vec![file("a.log", 12)]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    assert_eq!(
        app.sftp_path(),
        ".",
        "the pane's first path is not the server's home: `~` is not expanded by SFTP servers"
    );
    let note = note_after(&mut app, Duration::from_secs(2));
    assert_eq!(note, "", "the listing of `.` failed: {note}");

    // The two rules the setting names still say `.` where the home is meant.
    let settings = SftpSettings::default();
    assert_eq!(
        settings.start_dir(None),
        ".",
        "the cwd rule falls back to `.`"
    );
    assert_eq!(
        settings.start_dir(Some("/srv/log")),
        "/srv/log",
        "and a reported directory is still used"
    );
    let home = SftpSettings {
        remote_start_dir: "home".to_string(),
        ..SftpSettings::default()
    };
    assert_eq!(
        home.start_dir(Some("/srv/log")),
        ".",
        "the home rule is `.`"
    );
}

/// **A refused listing is the server's own sentence**, with the protocol's
/// code and the server's message.
///
/// The pane's note is the one line the person reads, and the fault is the one
/// place its words come from.
#[test]
fn a_refused_listing_names_the_servers_code_and_message() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(
        ".",
        Err(SftpFault::Refused(
            "SSH_FX_NO_SUCH_FILE (2): No such file or directory".to_string(),
        )),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    let note = block_after(&mut app, Duration::from_secs(2));
    for wanted in ["SSH_FX_NO_SUCH_FILE", "(2)", "No such file or directory"] {
        assert!(
            note.contains(wanted),
            "the pane's sentence does not name `{wanted}`: {note}"
        );
    }
    assert!(
        !note.contains("expected HANDLE"),
        "the pane still says an answer arrived in the wrong shape: {note}"
    );
}

#[test]
fn an_empty_directory_says_the_table_s_sentence() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with("/srv/log", listing(vec![]));
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    let note = note_after(&mut app, Duration::from_secs(2));
    let state =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::RemoteListing);
    assert!(
        note.contains(&state.sentence),
        "the pane did not say the empty directory's own sentence: {note}"
    );
    let action = state.action.expect("the empty listing carries an action");
    assert!(
        note.contains(&action),
        "the pane did not say what fills it: {note}"
    );
}

#[test]
fn a_listing_that_is_cut_says_it_was_cut() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(
        "/srv/log",
        Ok(RemoteListing {
            entries: vec![file("a.log", 12)],
            truncated: true,
        }),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    let note = note_after(&mut app, Duration::from_secs(2));
    assert!(
        note.contains("cut"),
        "the pane did not say that the listing was cut: {note}"
    );
}

#[test]
fn a_server_that_stops_answering_says_so_instead_of_listing() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(
        "/srv/log",
        Err(SftpFault::Timeout(emuterra_core::sftp::TimeoutKind::Stall)),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    note_after(&mut app, Duration::from_secs(2));
    let block = app
        .sftp_pane_view()
        .and_then(|view| view.state)
        .expect("a timed out listing shows a state block");
    // The fault is named, and the block says who could not be reached and
    // what to do — the pane's own note is empty beside it.
    assert_eq!(
        block.class,
        emuterra_ui::file_state::FaultClass::Unreachable
    );
    assert!(block.title.contains("web-1"), "{}", block.title);
    assert!(
        block.reason.contains("the server stopped answering"),
        "the block did not name the fault: {}",
        block.reason
    );
    assert!(!block.remedy.is_empty());
}

#[test]
fn a_server_that_answered_with_text_is_told_in_words() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(
        "/srv/log",
        Err(SftpFault::NotSftp {
            sample: "Mini welcome to the test server…".to_string(),
        }),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    let note = block_after(&mut app, Duration::from_secs(2));
    // The sentence is the **catalogue's** row: it names the cause and shows
    // what the server sent — the greeting, not the number its first four
    // bytes spell.
    assert!(
        note.contains("ForceCommand"),
        "the pane did not name the usual cause: {note}"
    );
    assert!(
        note.contains("Mini welcome to the test server"),
        "the pane did not show what the server sent: {note}"
    );
}

#[test]
fn a_link_is_drawn_as_an_arrow_with_its_target() {
    let mut app = an_app();
    let lister = Scripted::new(Duration::ZERO).with(
        "/srv/log",
        listing(vec![link("current", "/srv/log/2026-10-22")]),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    note_after(&mut app, Duration::from_secs(2));

    let rows = app.sftp_rows();
    let row = rows
        .iter()
        .find(|row| row.name == "current")
        .expect("the link is on the screen");
    assert_eq!(
        row.target.as_deref(),
        Some("/srv/log/2026-10-22"),
        "the link has no target"
    );
    // And the **drawing** spells it as an arrow.
    let drawn = emuterra_ui::chrome::sftp_row_text(row);
    assert_eq!(drawn, "current -> /srv/log/2026-10-22");
}

// ── the worker's own shape ──────────────────────────────────────────────────

#[test]
fn the_worker_answers_with_the_path_it_belongs_to() {
    let mut worker = emuterra_ui::sftp_worker::SftpWorker::start(
        Scripted::new(Duration::ZERO).with("/srv/log", listing(vec![file("a.log", 1)])),
    );
    assert!(worker.list("/srv/log"));
    let mut events = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while events.is_empty() && Instant::now() < deadline {
        events = worker.drain();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(events.len(), 1, "the worker did not answer: {events:?}");
    match &events[0] {
        SftpEvent::Listing { path, entries, .. } => {
            assert_eq!(path, "/srv/log");
            assert_eq!(entries.len(), 1);
        }
        other => panic!("the answer is not a listing: {other:?}"),
    }
}

// ── the state file's own rules ─────────────────────────────────────────────

#[test]
fn a_missing_state_file_is_no_state_and_not_a_fault() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("sftp_state.toml");
    let read = emuterra_session::sftp_state::load(&path).expect("the load does not fail");
    assert!(read.is_none());
}

#[test]
fn a_state_file_that_does_not_parse_is_set_aside_and_never_deleted() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("sftp_state.toml");
    std::fs::write(&path, "this is not toml at all {{{").expect("the file is written");
    let error = emuterra_session::sftp_state::load(&path).expect_err("the load fails");
    let message = error.to_string();
    assert!(
        message.contains("bad-"),
        "the error does not name the set-aside file: {message}"
    );
    // The bytes are still there — in the file the error names.
    let set_aside = dir.path().join("sftp_state.toml.bad-");
    let mut found = false;
    for entry in std::fs::read_dir(dir.path()).expect("the directory") {
        let entry = entry.expect("the entry");
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("sftp_state.toml.bad-")
        {
            found = true;
        }
    }
    assert!(found, "the broken file was not set aside: {set_aside:?}");
}

#[test]
fn the_state_file_is_written_for_the_person_only() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("sftp_state.toml");
        let mut state = emuterra_session::sftp_state::SftpState::new();
        state.set_folder("web-1", "/srv/log");
        emuterra_session::sftp_state::save(&path, &state).expect("the state is written");
        let mode = std::fs::metadata(&path)
            .expect("the file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the state file is not owner-only");
    }
}

#[test]
fn the_state_path_is_the_data_directory() {
    let paths = emuterra_session::Paths::resolve();
    let file = paths.sftp_state_file();
    assert!(file.ends_with("sftp_state.toml"), "the file: {file:?}");
    assert_eq!(file.parent(), Some(paths.data.as_path()));
}

/// **A listing that was refused is not remembered as the folder.**
///
/// The remembered folder is what the pane opens next time, so a path the
/// server refused (such as `~`) must not become the place every later
/// visit starts in. The state file is the program's own record, and the test
/// reads it rather than the pane's field.
#[test]
fn a_failed_listing_is_not_remembered_as_the_folder() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let state_path = dir.path().join("sftp-state.toml");
    let mut app = an_app()
        .set_sftp_settings(SftpSettings::default().with_state_path(Some(state_path.clone())));
    let lister = Scripted::new(Duration::ZERO).with(
        ".",
        Err(SftpFault::Refused(
            "SSH_FX_NO_SUCH_FILE (2): No such file or directory".to_string(),
        )),
    );
    app.open_sftp_pane_with(Box::new(lister), Some("web-1".into()));
    let note = block_after(&mut app, Duration::from_secs(2));
    assert!(
        note.contains("SSH_FX_NO_SUCH_FILE"),
        "the listing did not fail, so the test proves nothing: {note}"
    );

    let state = emuterra_session::sftp_state::load(&state_path)
        .expect("the state file is readable")
        .unwrap_or_default();
    assert_eq!(
        state.folder("web-1"),
        None,
        "a folder whose listing was refused was remembered, so the next visit starts at the \
         failure again"
    );
}

/// The Files page must not read **whichever**
/// browser happens to be in place, or it says "no remote side" over an ssh session when the
/// SFTP side tab was never shown, and shows **another session's** listing
/// after a tab change. The page brings the active session's own browser.
#[test]
fn the_files_page_shows_the_active_sessions_remote_and_not_anothers() {
    let mut app = an_app();
    // Tab A has a remote side (a scripted lister); a second, local tab follows it.
    app.open_sftp_pane_with(
        Box::new(Scripted::new(Duration::ZERO).with("/", listing(vec![file("a.txt", 1)]))),
        Some("web-1".to_string()),
    );
    assert!(app.open_local_tab(), "a second tab");
    // The active tab is the **local** one: the page must not show web-1's listing.
    app.open_files_tab();
    let tab = app.files_tab().expect("the Files tab");
    assert!(
        !tab.remote_available,
        "a local session's Files page showed another session's remote side"
    );
}

/// A lister that **counts** its listings.
struct Counting(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl DirectoryLister for Counting {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        listing(vec![file("a.txt", 1)])
    }
}

impl RemoteFiles for Counting {
    fn mkdir(&mut self, _p: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no".to_string()))
    }
    fn rename(&mut self, _o: &str, _n: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no".to_string()))
    }
    fn remove(&mut self, _p: &str, _d: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no".to_string()))
    }
    fn set_permissions(&mut self, _p: &str, _m: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no".to_string()))
    }
    fn stat(&mut self, _p: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other("no".to_string()))
    }
}

/// The Files page's *Refresh* re-reads **both** panes. A
/// file removed on the server by another connection stayed in the remote listing
/// when the refresh was made with the local pane focused.
#[test]
fn the_files_pages_refresh_re_reads_the_remote_pane_too() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut app = an_app();
    app.open_sftp_pane_with(Box::new(Counting(asked.clone())), Some("web-1".to_string()));
    app.open_files_tab();
    // Let the first listing arrive.
    let deadline = Instant::now() + Duration::from_secs(3);
    while asked.load(std::sync::atomic::Ordering::SeqCst) == 0 && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    let before = asked.load(std::sync::atomic::Ordering::SeqCst);
    assert!(before >= 1, "the remote pane was listed once");

    let map = app.refresh_hits((1200, 800));
    let spot = map
        .files_hits
        .iter()
        .find(|s| {
            s.hit
                == emuterra_ui::chrome::Hit::FilesTool(
                    emuterra_ui::transfer_queue::PaneSide::Local,
                    emuterra_ui::chrome::FilesPageTool::Refresh,
                )
        })
        .expect("the page has a Refresh button")
        .band;
    app.click_at(spot.x + spot.w / 2.0, spot.y + spot.h / 2.0);

    let deadline = Instant::now() + Duration::from_secs(3);
    while asked.load(std::sync::atomic::Ordering::SeqCst) == before && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        asked.load(std::sync::atomic::Ordering::SeqCst) > before,
        "Refresh did not ask the server again"
    );
}

// ── the pane's status line while it waits and after it fails (Files redesign) ──

#[test]
fn the_status_line_names_the_host_when_slow_and_is_empty_beside_a_failure_block() {
    use emuterra_core::sftp::{SftpFault, TimeoutKind};
    use emuterra_ui::file_state::{still_waiting, LoadPhase};
    use emuterra_ui::sftp_pane::{SftpPane, SftpSettings};

    let worker = emuterra_ui::sftp_worker::SftpWorker::start(
        Scripted::new(Duration::from_secs(5)).with("/srv", listing(vec![])),
    );
    let mut pane = SftpPane::with_worker(SftpSettings::default(), worker, Some("demo-1".into()));
    pane.open("/srv");
    let t0 = Instant::now();
    assert_eq!(
        pane.note_at(t0),
        "",
        "a listing in flight says nothing in words until it is slow"
    );
    let later = t0 + Duration::from_secs(11);
    assert_eq!(pane.load_phase(later), LoadPhase::Slow);
    assert_eq!(pane.note_at(later), still_waiting(Some("demo-1")));

    assert!(pane.apply(SftpEvent::Failed {
        path: "/srv".into(),
        fault: SftpFault::Timeout(TimeoutKind::Idle),
    }));
    assert_eq!(
        pane.note_at(later),
        "",
        "the block says it, not the status line"
    );
    assert!(pane
        .state_block()
        .expect("a block")
        .title
        .contains("demo-1"));
}
