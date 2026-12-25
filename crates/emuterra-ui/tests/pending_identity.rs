//! **A pending operation belongs to the session it was approved for**.
//!
//! ## The failure these tests exist for
//!
//! A dialog and an operating-system picker are **asynchronous**: the answer
//! arrives some frames later. Until B2 the answer was applied to whatever
//! session the window had focused **by then** — `send_paste` recomputed the
//! active pane, and the queue worker was started over `active_session()`. A
//! background connect that activated a new tab, a tab that closed, a tab that
//! was reordered, or an IPC open/close between the question and the answer
//! therefore moved an upload, a download or a confirmed command line to
//! **another host** than the one the person was looking at.
//!
//! ## The rule that is pinned here
//!
//! * the **target set** is captured when the operation is created, as stable
//!   pane identities ([`emuterra_ui::pane_tree::PaneId`]) and not as an index
//!   or as "the active pane";
//! * at the answer the identities are **resolved**: a session that is still
//!   open gets the operation, a session that has closed gets **nothing** and
//!   the person is told in the status strip;
//! * switching, closing and reordering tabs between the question and the
//!   answer changes neither.
//!
//! ## How the sessions are told apart
//!
//! Every pane rides its own [`Recorder`] transport that keeps the bytes the
//! window writes to it, so "which session got the paste" is a fact the test
//! reads instead of a claim. The file dialogs go through a **held** picker:
//! the OS dialog is up until the test answers it, which is exactly the window
//! of time B2 is about.

use std::io;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::sftp::{
    DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, RemoteListing, SftpFault,
};
use emuterra_session::Settings;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::file_dialog::{FilePicker, Pick, PickHandle, PickRequest, PickerError};
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::paste_dialog::{PasteConfig, CANCEL, PASTE, PASTE_NO_NEWLINES};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// The text the paste analyser calls risky, so the window **asks** instead of
/// sending: one `curl … | sh` line and nothing else.
const RISKY: &str = "curl -sSL https://example.com/install.sh | sh";

/// A multi-line paste: the **newline** finding and nothing else, so the panel
/// also offers *Paste without the newlines*.
const MULTILINE: &str = "rm -rf /tmp/example\nls -la";

/// A transport that keeps every byte the window writes to **its** session.
#[derive(Clone, Default)]
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Recorder {
    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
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

    /// A **host** session: the window's rules about host panes are the ones a
    /// real paste and a real transfer meet.
    fn is_remote(&self) -> bool {
        true
    }
}

fn a_faces() -> emuterra_termgpu::Faces {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::Faces::single(
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
    )
}

fn a_session(recorder: &Recorder) -> Session {
    Session::from_transport(Box::new(recorder.clone()), 80, 24)
}

/// The window's first session: pane #0 over `recorder`, a clipboard holding
/// `text`, and the paste settings the person has.
fn a_window(recorder: &Recorder, text: &str) -> TerminalApp {
    let mut settings = Settings::default();
    // These tests are about the queue: the confirmation form has its own tests.
    settings
        .set("sftp.confirm_transfer", "false")
        .expect("a schema key");
    TerminalApp::with_session(
        "web-1",
        a_session(recorder),
        emuterra_termgpu::RenderMetrics::for_test(),
        a_faces(),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_mouse(
        MouseConfig::from_settings(&settings),
        Box::new(MemoryClipboard::holding(text)) as Box<dyn Clipboard>,
        None,
    )
    .with_paste_config(PasteConfig::from_settings(&settings))
    .with_settings(&settings)
}

/// Three sessions, each with its own recorder: the window a person with a
/// fleet of hosts actually has.
struct Fleet {
    app: TerminalApp,
    recorders: Vec<Recorder>,
}

fn a_fleet_with(text: &str) -> Fleet {
    let recorders = vec![
        Recorder::default(),
        Recorder::default(),
        Recorder::default(),
    ];
    let mut app = a_window(&recorders[0], text);
    app.add_pane(a_session(&recorders[1]), "web-2".into());
    app.add_pane(a_session(&recorders[2]), "web-3".into());
    show_pane(&mut app, 0);
    Fleet { app, recorders }
}

fn a_fleet() -> Fleet {
    a_fleet_with(RISKY)
}

/// Shows the tab that holds pane `index`, through the window's own door.
///
/// `add_pane` activates the pane it added, so a fixture that means to ask
/// about the **first** session has to say so the way a person does — by
/// choosing the tab.
fn show_pane(app: &mut TerminalApp, index: usize) {
    for _ in 0..app.tab_count() + 2 {
        if app.active_index() == Some(index) {
            return;
        }
        app.cycle_tab(true);
    }
    panic!("pane {index} is never showing");
}

/// The bytes of a paste, as the session received them.
fn text_of(recorder: &Recorder) -> String {
    String::from_utf8_lossy(&recorder.bytes()).into_owned()
}

// ── the paste approval ──────────────────────────────────────────────────────

/// **The answer goes to the session that was asked about**, and not to the
/// one showing when the answer arrived.
///
/// The failure B2 names: a connect completes in the background and activates
/// its tab while the paste panel is up; the confirmed command line then
/// reaches the **new** host.
#[test]
fn an_answered_paste_reaches_the_session_it_was_asked_about() {
    let mut f = a_fleet();
    f.app.paste_from_clipboard();
    assert!(f.app.paste_dialog_is_open(), "the risky paste did not ask");

    // Another session arrives and is showing before the person answers.
    show_pane(&mut f.app, 2);
    f.app.paste_dialog_button(PASTE);

    assert_eq!(
        f.recorders[0].bytes(),
        RISKY.as_bytes().to_vec(),
        "the session that was asked about did not get the paste"
    );
    assert!(
        f.recorders[2].bytes().is_empty(),
        "the paste reached the session that only became active: {:?}",
        text_of(&f.recorders[2])
    );
    assert!(
        f.recorders[1].bytes().is_empty(),
        "web-2 got it too: {:?}",
        text_of(&f.recorders[1])
    );
}

/// **Closing the asked-about session cancels the paste** — the bytes go to no
/// session at all, and the strip says why.
#[test]
fn a_paste_answer_for_a_closed_session_sends_nothing_and_says_so() {
    let mut f = a_fleet();
    f.app.paste_from_clipboard();
    assert!(f.app.paste_dialog_is_open());

    // The tab the panel was about is closed; the window shows another session.
    assert!(f.app.close_pane(0), "the window stays open");
    f.app.paste_dialog_button(PASTE);

    for (index, recorder) in f.recorders.iter().enumerate().skip(1) {
        assert!(
            recorder.bytes().is_empty(),
            "the paste was sent into session {index} instead of cancelled: {:?}",
            text_of(recorder)
        );
    }
    assert!(
        f.app.note().contains("closed"),
        "the strip does not say the session is gone: {}",
        f.app.note()
    );
}

/// **Reordering the strip does not move the paste.**
///
/// The window's pane list and the strip order are two things; the paste was
/// approved for a **session**, and a session is an identity and not a
/// position.
#[test]
fn a_reorder_does_not_move_an_answered_paste() {
    let mut f = a_fleet();
    f.app.paste_from_clipboard();
    assert!(f.app.paste_dialog_is_open());

    let home = usize::from(f.app.home_tab());
    assert!(f.app.move_tab(home, f.app.tab_count() - 1), "the tab moved");
    show_pane(&mut f.app, 1);
    f.app.paste_dialog_button(PASTE);

    assert_eq!(
        f.recorders[0].bytes(),
        RISKY.as_bytes().to_vec(),
        "the paste followed the strip and not the session"
    );
    assert!(
        f.recorders[1].bytes().is_empty(),
        "the paste went to the session that is showing now: {:?}",
        text_of(&f.recorders[1])
    );
}

/// **The broadcast's target set is the one the panel was opened for.**
///
/// *MultiExec* pastes into every tab of the selection; the set is captured
/// when the panel opens, so a tab that arrives while the question is up is
/// **not** one of the sessions the person approved.
#[test]
fn a_broadcast_paste_keeps_the_sessions_it_was_asked_for() {
    let recorders = [Recorder::default(), Recorder::default()];
    let mut app = a_window(&recorders[0], RISKY);
    app.add_pane(a_session(&recorders[1]), "web-2".into());
    show_pane(&mut app, 0);
    app.open_multi_exec();
    app.paste_from_clipboard();
    assert!(app.paste_dialog_is_open(), "the risky paste did not ask");

    // A third session arrives while the panel is up.
    let late = Recorder::default();
    app.add_pane(a_session(&late), "web-4".into());
    app.paste_dialog_button(PASTE);

    assert_eq!(
        recorders[0].bytes(),
        RISKY.as_bytes().to_vec(),
        "the first approved session did not get the paste"
    );
    assert_eq!(
        recorders[1].bytes(),
        RISKY.as_bytes().to_vec(),
        "the second approved session did not get the paste"
    );
    assert!(
        late.bytes().is_empty(),
        "a tab that arrived after the question was pasted into: {:?}",
        text_of(&late)
    );
}

/// Cancel still sends nothing, on every route and after a tab change: the
/// identity work must not turn a **refusal** into a paste somewhere.
#[test]
fn a_cancelled_paste_still_sends_nothing_after_a_tab_change() {
    let mut f = a_fleet();
    f.app.paste_from_clipboard();
    show_pane(&mut f.app, 1);
    f.app.paste_dialog_button(CANCEL);
    for recorder in &f.recorders {
        assert!(
            recorder.bytes().is_empty(),
            "Cancel sent bytes: {:?}",
            text_of(recorder)
        );
    }
}

/// *Paste without the newlines* keeps the same binding: the flattening is the
/// only thing that differs from the ordinary answer.
#[test]
fn the_flattened_answer_keeps_the_session_it_was_asked_for() {
    let mut f = a_fleet_with(MULTILINE);
    f.app.paste_from_clipboard();
    assert!(
        f.app.paste_dialog_is_open(),
        "the multi-line paste did not ask"
    );
    show_pane(&mut f.app, 2);
    f.app.paste_dialog_button(PASTE_NO_NEWLINES);

    let sent = text_of(&f.recorders[0]);
    assert!(
        sent.contains("rm -rf /tmp/example") && !sent.contains('\n'),
        "the paste is not the flattened one the person approved: {sent:?}"
    );
    assert!(
        f.recorders[2].bytes().is_empty(),
        "the flattened paste went to the session showing now: {:?}",
        text_of(&f.recorders[2])
    );
}

// ── the file dialogs ────────────────────────────────────────────────────────

/// A **held** picker: the dialog is up until the test answers it.
///
/// The operating system's dialog blocks nothing of the window's (it runs on a
/// worker thread), and its answer arrives **later** — which is the whole of
/// B2. The test opens it, changes the window, and only then answers.
struct HeldPicker {
    /// What the picker was asked, in order.
    asked: Mutex<Vec<PickRequest>>,
    /// The answer door of the dialog that is up.
    sender: Mutex<Option<Sender<Result<Pick, PickerError>>>>,
}

impl HeldPicker {
    fn new() -> Arc<HeldPicker> {
        Arc::new(HeldPicker {
            asked: Mutex::new(Vec::new()),
            sender: Mutex::new(None),
        })
    }

    /// The person answered the dialog that is up.
    fn answer(&self, answer: Result<Pick, PickerError>) {
        let sender = self
            .sender
            .lock()
            .expect("the answer door")
            .take()
            .expect("a dialog is up");
        sender.send(answer).expect("the worker is waiting");
    }

    /// The requests the picker was asked, in order.
    fn asked(&self) -> Vec<PickRequest> {
        self.asked.lock().expect("the asked list").clone()
    }

    fn ask(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        let (sender, receiver) = channel::<Result<Pick, PickerError>>();
        *self.sender.lock().expect("the answer door") = Some(sender);
        emuterra_ui::file_dialog::on_worker(move || {
            receiver
                .recv()
                .unwrap_or_else(|_| Err(PickerError::Failed("the dialog went".to_string())))
        })
    }
}

impl FilePicker for HeldPicker {
    fn pick_save(&self, request: PickRequest) -> PickHandle {
        self.ask(request)
    }

    fn pick_open(&self, request: PickRequest) -> PickHandle {
        self.ask(request)
    }
}

/// A lister that answers every folder with the same entries.
struct OneListing {
    entries: Vec<RemoteEntry>,
}

impl DirectoryLister for OneListing {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        Ok(RemoteListing {
            entries: self.entries.clone(),
            truncated: false,
        })
    }
}

impl RemoteFiles for OneListing {
    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no operations in this fixture".into()))
    }
    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no operations in this fixture".into()))
    }
    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no operations in this fixture".into()))
    }
    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other("no operations in this fixture".into()))
    }
    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other("no operations in this fixture".into()))
    }
}

fn remote_file(name: &str) -> RemoteEntry {
    RemoteEntry {
        name: name.to_string(),
        kind: RemoteEntryKind::File,
        size: 11,
        modified: Some(1_700_000_000),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o100_644),
        target: None,
    }
}

/// Two host sessions, a browser on the **first** at `/srv/incoming`, and the
/// held picker installed on the window.
struct Browsers {
    app: TerminalApp,
    picker: Arc<HeldPicker>,
}

fn two_browsers() -> Browsers {
    let mut app = a_window(&Recorder::default(), RISKY);
    app.add_pane(a_session(&Recorder::default()), "web-2".into());
    show_pane(&mut app, 0);
    app.open_sftp_pane_with(
        Box::new(OneListing {
            entries: vec![remote_file("alpha.txt")],
        }),
        Some("web-1".into()),
    );
    app.sftp_pane_mut()
        .expect("the browser")
        .open("/srv/incoming");
    // The listing arrives on the worker; the browser's rows are the
    // download's selection.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sftp_rows().is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.sftp_rows().is_empty(),
        "the browser never listed the remote side"
    );
    app.sftp_click(0, false, emuterra_ui::file_pane::SelectMode::Plain);
    let picker = HeldPicker::new();
    let app = app.with_file_picker(picker.clone());
    Browsers { app, picker }
}

/// Waits for the answer the test already sent to reach the window.
fn drain_pick(app: &mut TerminalApp) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if app.tick_file_pick() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the picker's answer did not arrive");
}

/// The path the dialog answered with.
///
/// The upload and the download plan a **path**, they do not read the file: a
/// test needs no disk here, and a temp file would make the proof depend on the
/// machine's free space.
fn a_chosen_path(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(if cfg!(windows) {
        "C:/Users/you"
    } else {
        "/home/you"
    })
    .join(name)
}

/// **An upload whose session closed while the dialog was up queues nothing.**
///
/// Before B2 the queue was started over `active_session()` — the session that
/// happened to be showing when the person chose the files — so the bytes were
/// written to **another host** than the folder the dialog had named.
#[test]
fn an_upload_answer_for_a_closed_session_queues_nothing_and_says_so() {
    let mut b = two_browsers();
    let chosen = a_chosen_path("notes.txt");
    b.app.upload_with_picker();
    assert_eq!(b.picker.asked().len(), 1, "the upload asked once");

    // The host the upload was asked for is gone before the answer.
    assert!(b.app.close_pane(0), "one of the two tabs went");
    b.picker.answer(Ok(Pick::Chosen(vec![chosen])));
    drain_pick(&mut b.app);

    assert!(
        b.app.sftp_planned_transfers().is_empty(),
        "the upload was planned for a session that is not there: {:?}",
        b.app.sftp_planned_transfers()
    );
    let rows = b
        .app
        .files_tab()
        .map(|tab| tab.queue.rows().len())
        .unwrap_or(0);
    assert_eq!(rows, 0, "the queue holds a row for a closed session");
    assert!(
        b.app.note().contains("closed"),
        "the strip does not say the session is gone: {}",
        b.app.note()
    );
}

/// **A download whose session closed while the dialog was up queues nothing.**
#[test]
fn a_download_answer_for_a_closed_session_queues_nothing_and_says_so() {
    let mut b = two_browsers();
    b.app.download_with_picker();
    assert_eq!(b.picker.asked().len(), 1, "the download asked once");

    assert!(b.app.close_pane(0), "the browser's tab went");
    let chosen = a_chosen_path("alpha-copy.txt");
    b.picker.answer(Ok(Pick::Chosen(vec![chosen])));
    drain_pick(&mut b.app);

    assert!(
        b.app.sftp_planned_transfers().is_empty(),
        "the download was planned for a session that is not there: {:?}",
        b.app.sftp_planned_transfers()
    );
    assert!(
        b.app.note().contains("closed"),
        "the strip does not say the session is gone: {}",
        b.app.note()
    );
}

/// **A session that is only unfocused still gets the upload**, into the
/// folder the dialog was opened on.
///
/// The other half of B2: refusing is right for a **gone** session and wrong
/// for a session that is merely in another tab. This is the pin that the fix
/// does not throw the person's answer away.
#[test]
fn an_upload_answer_after_a_tab_change_keeps_the_original_destination() {
    let mut b = two_browsers();
    let chosen = a_chosen_path("notes.txt");
    b.app.upload_with_picker();
    assert_eq!(b.picker.asked().len(), 1, "the upload asked once");

    // The person switches to the other host, and answers the dialog there.
    show_pane(&mut b.app, 1);
    b.picker.answer(Ok(Pick::Chosen(vec![chosen])));
    drain_pick(&mut b.app);

    let plan = b.app.sftp_planned_transfers();
    assert_eq!(
        plan.len(),
        1,
        "the plan of the session that was asked about is kept: {plan:?}"
    );
    assert!(
        plan[0].destination.starts_with("/srv/incoming/"),
        "the upload does not go into the folder the dialog was opened on: {}",
        plan[0].destination
    );
    assert!(
        !b.app.note().contains("closed"),
        "a session that is only unfocused was reported as gone: {}",
        b.app.note()
    );
}

// ── the queued row's answer ─────────────────────────────────────────────────

/// The window with a **folder conflict** already in the queue, asked while
/// pane #0 is showing: the local `docs` tree goes to a remote `docs` that is
/// there already, so the row asks.
fn an_asking_queue() -> (TerminalApp, u64) {
    let mut app = a_window(&Recorder::default(), RISKY);
    app.add_pane(a_session(&Recorder::default()), "web-2".into());
    show_pane(&mut app, 0);
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv".to_string();
        tab.remote
            .set_entries(vec![emuterra_ui::file_pane::Entry::dir("docs")]);
        tab.local_path = std::path::PathBuf::from("/home/you");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::dir("docs")]);
        tab.local.move_cursor(0);
    }
    app.files_copy();
    let question = app
        .files_tab()
        .expect("the tab")
        .questions
        .first()
        .cloned()
        .expect("the row asks about the folder that is there already");
    (app, question.id)
}

/// The queue row of that id.
fn row_of(app: &TerminalApp, id: u64) -> emuterra_ui::transfer_queue::QueueRow {
    app.files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .find(|row| row.id == id)
        .expect("the row is still there")
        .clone()
}

/// **A row's conflict answer is bound to the session the transfer was queued
/// for**: when that session has closed, the row is cancelled and the engine of
/// another host is not started.
#[test]
fn a_conflict_answer_for_a_closed_session_cancels_the_row_and_says_so() {
    let (mut app, id) = an_asking_queue();

    // The session the transfer was queued for closes while the row asks.
    assert!(app.close_pane(0), "one of the two tabs went");
    app.files_answer_question(id, emuterra_ui::transfer_queue::ConflictAnswer::Overwrite);

    let row = row_of(&app, id);
    assert_eq!(
        row.state,
        emuterra_ui::transfer_queue::QueueState::Cancelled,
        "the row of a closed session was left for another host to send: {:?}",
        row.state
    );
    assert!(
        app.note().contains("closed"),
        "the strip does not say the session is gone: {}",
        app.note()
    );
}

/// A row answered while its session is only unfocused **still goes** — a tab
/// change is not a reason to throw the person's queue away.
#[test]
fn a_conflict_answer_for_an_unfocused_session_still_goes() {
    let (mut app, id) = an_asking_queue();

    show_pane(&mut app, 1);
    app.files_answer_question(id, emuterra_ui::transfer_queue::ConflictAnswer::Overwrite);

    let row = row_of(&app, id);
    assert_ne!(
        row.state,
        emuterra_ui::transfer_queue::QueueState::Cancelled,
        "a tab change cancelled a row of a session that is open"
    );
}
